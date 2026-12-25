//! What the game needs from Linux beyond its window: the graphics card, the
//! screen's size, full screen, and somewhere to keep files.
//!
//! System libraries are opened while running, so the program starts, with less
//! to offer, where one of them is missing.
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use x11_dl::xlib::{self, Xlib};

#[link(name = "dl")]
extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// A system library, open until the program ends.
pub(crate) struct Library(*mut c_void);

impl Library {
    /// Opens the first of `names` that can be.
    pub(crate) fn open(names: &[&str]) -> Option<Self> {
        const RTLD_NOW: c_int = 2;
        names.iter().find_map(|name| {
            let name = CString::new(*name).ok()?;
            // SAFETY: `name` ends in nul.
            let library = unsafe { dlopen(name.as_ptr(), RTLD_NOW) };
            (!library.is_null()).then_some(Self(library))
        })
    }

    /// Finds a function.
    ///
    /// # Safety
    /// `F` must be a function pointer of the function's real type.
    pub(crate) unsafe fn get<F: Copy>(&self, name: &CStr) -> Result<F, String> {
        assert_eq!(std::mem::size_of::<F>(), std::mem::size_of::<*mut c_void>());
        let found = dlsym(self.0, name.as_ptr());
        if found.is_null() {
            return Err(format!("{} is missing", name.to_string_lossy()));
        }
        Ok(std::mem::transmute_copy(&found))
    }
}

// -------------------------------------------------------------- closing

static ASKED_TO_QUIT: AtomicBool = AtomicBool::new(false);

/// From now on, lets the game close by itself, saving its settings, when
/// something such as Batocera's Hotkey+Start asks it to end. Asking a second
/// time ends it at once.
pub fn quit_when_asked() {
    extern "C" fn asked(signal_number: c_int) {
        ASKED_TO_QUIT.store(true, Ordering::Relaxed);
        // SAFETY: allowed inside a handler; 0 is the usual way to end.
        unsafe { signal(signal_number, 0) };
    }
    const SIGTERM: c_int = 15;
    // SAFETY: the handler does nothing that isn't allowed in one.
    unsafe { signal(SIGTERM, asked as extern "C" fn(c_int) as usize) };
}

pub fn asked_to_quit() -> bool {
    ASKED_TO_QUIT.load(Ordering::Relaxed)
}

extern "C" {
    fn signal(number: c_int, handler: usize) -> usize;
}

// ---------------------------------------------------------------- files

/// Where ROMs and settings are kept: an AppImage can't write beside itself.
pub fn data_dir() -> PathBuf {
    let var = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    data_dir_from(var("XDG_DATA_HOME"), var("HOME"))
}

fn data_dir_from(data: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    let base = data.or_else(|| home.map(|h| h.join(".local/share"))).unwrap_or_default();
    base.join("digdug-voxel")
}

/// The folder the AppImage file is in, if this is one.
pub fn appimage_dir() -> Option<PathBuf> {
    let file = PathBuf::from(std::env::var_os("APPIMAGE")?);
    file.parent().map(Path::to_path_buf)
}

/// Batocera's own ROM folders that may have the game.
pub const BATOCERA_ROMS: [&str; 2] = ["/userdata/roms/mame", "/userdata/roms/fbneo"];

pub fn is_batocera() -> bool {
    Path::new("/userdata/roms").is_dir()
}

// --------------------------------------------------------------- screen

/// A connection of our own to the X server: minifb doesn't share its one.
struct X {
    lib: Xlib,
    display: *mut xlib::Display,
}

impl X {
    fn open() -> Option<Self> {
        let lib = Xlib::open().ok()?;
        // SAFETY: a null name means the usual display.
        let display = unsafe {
            (lib.XInitThreads)();
            (lib.XOpenDisplay)(std::ptr::null())
        };
        (!display.is_null()).then_some(Self { lib, display })
    }

    fn root(&self) -> xlib::Window {
        // SAFETY: the display is open.
        unsafe { (self.lib.XDefaultRootWindow)(self.display) }
    }

    fn atom(&self, name: &CStr) -> xlib::Atom {
        // SAFETY: the display is open and `name` ends in nul.
        unsafe { (self.lib.XInternAtom)(self.display, name.as_ptr(), 0) }
    }

    /// Left, top, width and height of the main monitor.
    fn monitor(&self) -> [i32; 4] {
        // SAFETY: the display is open; the list is read within its length and freed once.
        unsafe {
            if let Ok(randr) = x11_dl::xrandr::Xrandr::open() {
                let (mut event, mut error, mut n) = (0, 0, 0);
                if (randr.XRRQueryExtension)(self.display, &mut event, &mut error) != 0 {
                    let list = (randr.XRRGetMonitors)(self.display, self.root(), 1, &mut n);
                    if !list.is_null() {
                        let all = std::slice::from_raw_parts(list, n.max(0) as usize);
                        let main = all.iter().find(|m| m.primary != 0).or(all.first());
                        let found = main.map(|m| [m.x, m.y, m.width, m.height]);
                        (randr.XRRFreeMonitors)(list);
                        if let Some(m) = found.filter(|m| m[2] > 0 && m[3] > 0) {
                            return m;
                        }
                    }
                }
            }
            let screen = (self.lib.XDefaultScreen)(self.display);
            let (w, h) = (self.lib.XDisplayWidth, self.lib.XDisplayHeight);
            [0, 0, w(self.display, screen), h(self.display, screen)]
        }
    }

    /// Where a window is on the screen.
    fn place(&self, window: xlib::Window) -> Option<[i32; 4]> {
        // SAFETY: the display is open and the results are valid to write.
        unsafe {
            let mut a: xlib::XWindowAttributes = std::mem::zeroed();
            if (self.lib.XGetWindowAttributes)(self.display, window, &mut a) == 0 {
                return None;
            }
            let (mut x, mut y, mut child) = (0, 0, 0);
            (self.lib.XTranslateCoordinates)(self.display, window, self.root(), 0, 0, &mut x, &mut y, &mut child);
            Some([x, y, a.width, a.height])
        }
    }

    fn move_to(&self, window: xlib::Window, [x, y, w, h]: [i32; 4]) {
        // SAFETY: as above.
        unsafe {
            (self.lib.XMoveResizeWindow)(self.display, window, x, y, w.max(1) as c_uint, h.max(1) as c_uint);
        }
    }

    /// True if a window manager that knows full screen is running.
    fn managed(&self) -> bool {
        let name = self.atom(c"_NET_SUPPORTING_WM_CHECK");
        let (mut kind, mut format, mut n, mut left) = (0, 0, 0, 0);
        let mut data = std::ptr::null_mut();
        // SAFETY: as above; the data is freed once.
        unsafe {
            (self.lib.XGetWindowProperty)(
                self.display, self.root(), name, 0, 1, 0, xlib::AnyPropertyType as c_ulong,
                &mut kind, &mut format, &mut n, &mut left, &mut data,
            );
            if !data.is_null() {
                (self.lib.XFree)(data.cast());
            }
        }
        n > 0
    }

    fn ask_fullscreen(&self, window: xlib::Window, on: bool) {
        let state = self.atom(c"_NET_WM_STATE");
        let full = self.atom(c"_NET_WM_STATE_FULLSCREEN");
        let mut data = xlib::ClientMessageData::new();
        // The last number says a program asks, not a pager.
        for (i, v) in [c_long::from(on), full as c_long, 0, 1].into_iter().enumerate() {
            data.set_long(i, v);
        }
        let message = xlib::XClientMessageEvent {
            type_: xlib::ClientMessage,
            serial: 0,
            send_event: 1,
            display: self.display,
            window,
            message_type: state,
            format: 32,
            data,
        };
        let mask = xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask;
        // SAFETY: the event is complete and outlives the call.
        unsafe {
            (self.lib.XSendEvent)(self.display, self.root(), 0, mask, &mut xlib::XEvent::from(message));
        }
    }
}

impl Drop for X {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once. Closing sends what is waiting.
        unsafe { (self.lib.XCloseDisplay)(self.display) };
    }
}

/// Left, top, width and height of the main monitor.
pub fn monitor() -> Option<[i32; 4]> {
    X::open().map(|x| x.monitor())
}

/// The middle of a monitor, `w` by `h`.
pub fn centred([left, top, width, height]: [i32; 4], w: i32, h: i32) -> [i32; 4] {
    [left + ((width - w) / 2).max(0), top + ((height - h) / 2).max(0), w, h]
}

/// Fills the screen with a window, or puts it back at `saved`, or in the
/// middle if it never had another place.
pub fn set_fullscreen(window: c_ulong, on: bool, saved: &mut Option<[i32; 4]>) {
    let Some(x) = X::open() else { return };
    let managed = x.managed();
    if managed {
        x.ask_fullscreen(window, on);
    }
    if on {
        *saved = x.place(window);
        if !managed {
            x.move_to(window, x.monitor());
        }
        return;
    }
    match saved.take() {
        // A window manager puts it back by itself.
        Some(_) if managed => {}
        Some(place) => x.move_to(window, place),
        None => {
            let m = x.monitor();
            x.move_to(window, centred(m, m[2] * 2 / 3, m[3] * 2 / 3));
        }
    }
}

/// Makes a window wider or narrower by `by`, no narrower than `least`.
pub fn widen(window: c_ulong, by: i32, least: i32) {
    let Some(x) = X::open() else { return };
    if let Some([_, _, w, h]) = x.place(window) {
        // SAFETY: the display is open.
        unsafe { (x.lib.XResizeWindow)(x.display, window, (w + by).max(least) as c_uint, h as c_uint) };
    }
}

// -------------------------------------------------------- graphics card

type Handle = *mut c_void;

macro_rules! egl_functions {
    ($($name:ident: fn($($arg:ty),*) -> $ret:ty;)*) => {
        #[allow(non_snake_case)]
        struct Egl { $($name: unsafe extern "C" fn($($arg),*) -> $ret,)* }
        impl Egl {
            fn load() -> Result<Self, String> {
                let library = Library::open(&["libEGL.so.1", "libEGL.so"]).ok_or("libEGL is not installed")?;
                // SAFETY: the types are those of the EGL 1.4 headers.
                Ok(Self { $($name: unsafe {
                    library.get(CStr::from_bytes_with_nul_unchecked(concat!(stringify!($name), "\0").as_bytes()))?
                },)* })
            }
        }
    };
}

egl_functions! {
    eglBindAPI: fn(c_uint) -> c_uint;
    eglChooseConfig: fn(Handle, *const i32, *mut Handle, i32, *mut i32) -> c_uint;
    eglCreateContext: fn(Handle, Handle, Handle, *const i32) -> Handle;
    eglCreateWindowSurface: fn(Handle, Handle, c_ulong, *const i32) -> Handle;
    eglDestroyContext: fn(Handle, Handle) -> c_uint;
    eglDestroySurface: fn(Handle, Handle) -> c_uint;
    eglGetConfigAttrib: fn(Handle, Handle, i32, *mut i32) -> c_uint;
    eglGetDisplay: fn(*mut xlib::Display) -> Handle;
    eglGetError: fn() -> i32;
    eglGetProcAddress: fn(*const c_char) -> Handle;
    eglInitialize: fn(Handle, *mut i32, *mut i32) -> c_uint;
    eglMakeCurrent: fn(Handle, Handle, Handle, Handle) -> c_uint;
    eglSwapBuffers: fn(Handle, Handle) -> c_uint;
    eglSwapInterval: fn(Handle, i32) -> c_uint;
    eglTerminate: fn(Handle) -> c_uint;
}

fn egl() -> Result<&'static Egl, String> {
    static EGL: OnceLock<Result<Egl, String>> = OnceLock::new();
    EGL.get_or_init(Egl::load).as_ref().map_err(Clone::clone)
}

/// Finds an OpenGL function by its nul-ended name.
pub(crate) fn gl_function(name: &'static str) -> Option<Handle> {
    let name = CStr::from_bytes_with_nul(name.as_bytes()).ok()?;
    // SAFETY: `name` ends in nul.
    let found = unsafe { (egl().ok()?.eglGetProcAddress)(name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

/// An OpenGL 3.3 context drawing in a window, current on this thread.
pub(crate) struct Surface {
    egl: &'static Egl,
    display: Handle,
    context: Handle,
    surface: Handle,
    /// Closed after the rest, which draws through it.
    _x: X,
}

impl Surface {
    pub(crate) fn new(window: c_ulong) -> Result<Self, String> {
        let egl = egl()?;
        let x = X::open().ok_or("no X display")?;
        // SAFETY: the window is open, every list ends in EGL_NONE, and what
        // was made is destroyed by `Drop` on failure.
        unsafe {
            let mut a: xlib::XWindowAttributes = std::mem::zeroed();
            if (x.lib.XGetWindowAttributes)(x.display, window, &mut a) == 0 {
                return Err("the window can't be read".into());
            }
            let visual = (x.lib.XVisualIDFromVisual)(a.visual) as i32;
            let display = Self::display(egl, x.display);
            let null: Handle = std::ptr::null_mut();
            if display.is_null() || (egl.eglInitialize)(display, null.cast(), null.cast()) == 0 {
                return Err("EGL would not start".into());
            }
            let mut this = Self { egl, display, context: null, surface: null, _x: x };
            const OPENGL_API: c_uint = 0x30A2;
            if (egl.eglBindAPI)(OPENGL_API) == 0 {
                return Err("the driver has no desktop OpenGL".into());
            }
            let config = this.config(visual).ok_or("no suitable pixel format")?;
            // Version 3.3, core profile.
            let wanted = [0x3098, 3, 0x30FB, 3, 0x30FD, 1, NONE];
            this.context = (egl.eglCreateContext)(display, config, null, wanted.as_ptr());
            if this.context.is_null() {
                return Err("the driver has no OpenGL 3.3".into());
            }
            this.surface = (egl.eglCreateWindowSurface)(display, config, window, [NONE].as_ptr());
            if this.surface.is_null()
                || (egl.eglMakeCurrent)(display, this.surface, this.surface, this.context) == 0
            {
                return Err(format!("OpenGL would not start in the window ({:#x})", (egl.eglGetError)()));
            }
            // No waiting for the monitor: `--fps` sets the pace.
            (egl.eglSwapInterval)(display, 0);
            Ok(this)
        }
    }

    /// The EGL side of an X display. Newer drivers are told that it is one,
    /// since guessing goes wrong where `WAYLAND_DISPLAY` is set too.
    unsafe fn display(egl: &Egl, x: *mut xlib::Display) -> Handle {
        const PLATFORM_X11: c_uint = 0x31D5;
        let get = (egl.eglGetProcAddress)(c"eglGetPlatformDisplayEXT".as_ptr());
        if !get.is_null() {
            let get: unsafe extern "C" fn(c_uint, *mut xlib::Display, *const i32) -> Handle = std::mem::transmute(get);
            let found = get(PLATFORM_X11, x, std::ptr::null());
            if !found.is_null() {
                return found;
            }
        }
        (egl.eglGetDisplay)(x)
    }

    /// A pixel format with depth that suits the window's own.
    unsafe fn config(&self, visual: i32) -> Option<Handle> {
        // Window surfaces, desktop OpenGL, 8 bits a colour, 24 of depth.
        let wanted = [0x3033, 4, 0x3040, 8, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3025, 24, NONE];
        let mut all = [std::ptr::null_mut(); 256];
        let mut n = 0;
        (self.egl.eglChooseConfig)(self.display, wanted.as_ptr(), all.as_mut_ptr(), all.len() as i32, &mut n);
        all[..n.clamp(0, all.len() as i32) as usize].iter().copied().find(|config| {
            const NATIVE_VISUAL_ID: i32 = 0x302E;
            let mut id = 0;
            (self.egl.eglGetConfigAttrib)(self.display, *config, NATIVE_VISUAL_ID, &mut id) != 0 && id == visual
        })
    }

    pub(crate) fn swap(&self) {
        // SAFETY: both were made by `new`.
        unsafe { (self.egl.eglSwapBuffers)(self.display, self.surface) };
    }
}

const NONE: i32 = 0x3038;

impl Drop for Surface {
    fn drop(&mut self) {
        let null: Handle = std::ptr::null_mut();
        // SAFETY: made by `new`, or null, and destroyed once.
        unsafe {
            (self.egl.eglMakeCurrent)(self.display, null, null, null);
            if !self.surface.is_null() {
                (self.egl.eglDestroySurface)(self.display, self.surface);
            }
            if !self.context.is_null() {
                (self.egl.eglDestroyContext)(self.display, self.context);
            }
            (self.egl.eglTerminate)(self.display);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_go_to_the_users_data_folder() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(data_dir_from(p("/data"), p("/home/a")), Path::new("/data/digdug-voxel"));
        assert_eq!(data_dir_from(None, p("/home/a")), Path::new("/home/a/.local/share/digdug-voxel"));
    }

    #[test]
    fn a_window_too_big_for_the_monitor_keeps_its_corner_on_it() {
        assert_eq!(centred([1920, 0, 1000, 800], 500, 400), [2170, 200, 500, 400]);
        assert_eq!(centred([1920, 0, 1000, 800], 1500, 900), [1920, 0, 1500, 900]);
    }

    #[test]
    fn missing_libraries_and_functions_are_reported() {
        assert!(Library::open(&["libdigdug-no-such.so"]).is_none());
        let c = Library::open(&["libdigdug-no-such.so", "libc.so.6"]).unwrap();
        // SAFETY: the function is never called.
        assert!(unsafe { c.get::<unsafe extern "C" fn()>(c"digdug_no_such") }.is_err());
    }
}
