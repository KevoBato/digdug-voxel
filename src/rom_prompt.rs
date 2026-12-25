//! Asks for `digdug.zip` on Windows and Linux when the game starts without its
//! ROMs.
#[cfg(windows)]
use std::ffi::c_void;
use std::path::Path;
#[cfg(windows)]
use std::path::PathBuf;

use digdug_re::display::{show_scaled, SCALE_MODE};
use digdug_re::menu::Presses;
use digdug_re::pad::Pads;
use digdug_re::rom::{install_zip, DigDugRoms, NOT_FOUND};
use digdug_re::setup_screen::{Choice, SetupScreen, HEIGHT, WIDTH};
use minifb::{MouseButton, MouseMode, Window, WindowOptions};
#[cfg(windows)]
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
};

/// Keeps asking until a good zip is chosen, or returns None if the player
/// gives up. The ROMs are kept beside the program, so it only asks once.
/// `screen` is the size of the monitor, and `why` the error that led here.
pub fn ask(screen: (usize, usize), why: &str) -> Option<DigDugRoms> {
    #[cfg(windows)]
    let folder = std::env::current_exe().ok()?.parent()?.join("roms").join("extracted");
    #[cfg(target_os = "linux")]
    let folder = digdug_re::linux::data_dir().join("roms").join("extracted");
    // Whole multiples keep the letters sharp.
    let times = (screen.1 * 7 / 10 / HEIGHT).min(screen.0 / WIDTH).max(1);
    let (w, h) = (WIDTH * times, HEIGHT * times);
    // A window manager may not fill the screen with one of a fixed size.
    let options = WindowOptions { resize: cfg!(target_os = "linux"), scale_mode: SCALE_MODE, ..WindowOptions::default() };
    let mut window = match Window::new("Dig Dug", w, h, options) {
        Ok(window) => window,
        Err(e) => {
            eprintln!("Could not open a window to ask for digdug.zip: {e}");
            return None;
        }
    };
    window.set_position((screen.0.saturating_sub(w) / 2) as isize, (screen.1.saturating_sub(h) / 2) as isize);
    window.set_target_fps(60);
    #[cfg(target_os = "linux")]
    if digdug_re::linux::is_batocera() {
        digdug_re::display::set_fullscreen(window.get_window_handle().cast(), true, &mut None);
    }

    let pads = Pads::new();
    #[cfg(windows)]
    let mut setup = SetupScreen::new();
    #[cfg(target_os = "linux")]
    let picker = linux::Picker::find();
    #[cfg(target_os = "linux")]
    let mut setup = if picker.is_some() { SetupScreen::new() } else { SetupScreen::look_again(linux::where_to()) };
    // On Linux a zip found by itself may have been a wrong one.
    if cfg!(target_os = "linux") && !why.starts_with(NOT_FOUND) {
        setup.refuse(why);
    }
    let mut presses = Presses::default();
    let mut picture = vec![0u32; WIDTH * HEIGHT];
    let (mut last_mouse, mut last_click, mut way) = (None, true, 0);
    while window.is_open() {
        let pad = pads.state();
        setup.draw(pad.kind.map(|k| k.label()), &mut picture);
        show_scaled(&mut window, &picture, WIDTH, HEIGHT).ok()?;

        way = pad.direction(way, 0.5);
        let held = if window.is_active() { crate::menu_keys(&window, &pad, way) } else { 0 };
        let mut choice = setup.press(presses.of(held, 1.0 / 60.0));
        let click = window.get_mouse_down(MouseButton::Left);
        let mouse = window.get_mouse_pos(MouseMode::Discard).map(|(x, y)| (x as i32, y as i32));
        // A resting mouse leaves the line to the keys.
        if let Some((x, y)) = mouse.filter(|_| mouse != last_mouse || click) {
            // The picture is as large as fits, in the middle.
            let (ww, wh) = window.get_size();
            let k = (ww as f32 / WIDTH as f32).min(wh as f32 / HEIGHT as f32).max(0.01);
            let inside = |v: i32, window: usize, size: usize| {
                ((v as f32 - (window as f32 - size as f32 * k) / 2.0) / k).floor() as i32
            };
            let at = (inside(x, ww, WIDTH), inside(y, wh, HEIGHT));
            choice = setup.point(at, click && !last_click).or(choice);
        }
        (last_mouse, last_click) = (mouse, click);

        match choice {
            Some(Choice::Quit) => return None,
            Some(Choice::ChooseZip) => {
                #[cfg(target_os = "linux")]
                let Some(picker) = &picker
                else {
                    match DigDugRoms::load_from_extracted_dir(Path::new("roms/extracted")) {
                        Ok(roms) => return Some(roms),
                        Err(e) if e.starts_with(NOT_FOUND) => setup.not_found(),
                        Err(e) => setup.refuse(&e),
                    }
                    continue;
                };
                #[cfg(windows)]
                let zip = pick_zip(window.get_window_handle());
                // Keeps the window alive meanwhile.
                #[cfg(target_os = "linux")]
                let zip = picker.pick(|| {
                    setup.draw(None, &mut picture);
                    show_scaled(&mut window, &picture, WIDTH, HEIGHT).is_ok() && window.is_open()
                });
                if let Some(zip) = zip {
                    match install(&zip, &folder) {
                        Ok(roms) => return Some(roms),
                        Err(e) => setup.refuse(&e),
                    }
                }
                // Whatever closed the file box must not count here too.
                last_click = true;
            }
            None => {}
        }
    }
    None
}

fn install(zip: &Path, folder: &Path) -> Result<DigDugRoms, String> {
    let bytes = std::fs::read(zip).map_err(|e| format!("Could not read the file: {e}"))?;
    install_zip(&bytes, folder)?;
    DigDugRoms::load_from_extracted_dir(folder)
}

#[cfg(windows)]
fn pick_zip(owner: *mut c_void) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (title, filter) = (wide("Choose digdug.zip"), wide("Zip files\0*.zip\0"));
    let mut file = vec![0u16; 32768];
    // SAFETY: the buffers outlive the call and `nMaxFile` is the real size.
    let chosen = unsafe {
        let mut open: OPENFILENAMEW = std::mem::zeroed();
        open.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        open.hwndOwner = owner as _;
        open.lpstrFilter = filter.as_ptr();
        open.lpstrFile = file.as_mut_ptr();
        open.nMaxFile = file.len() as u32;
        open.lpstrTitle = title.as_ptr();
        open.Flags = OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
        GetOpenFileNameW(&mut open) != 0
    };
    let end = file.iter().position(|c| *c == 0)?;
    chosen.then(|| std::ffi::OsString::from_wide(&file[..end]).into())
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// A program that shows a file box, as desktops have their own.
    pub struct Picker {
        program: PathBuf,
        args: &'static [&'static str],
    }

    const TITLE: &str = "--title=Choose digdug.zip";
    const PROGRAMS: [(&str, &[&str]); 3] = [
        ("zenity", &["--file-selection", TITLE, "--file-filter=Zip files | *.zip *.ZIP"]),
        ("kdialog", &["--title", "Choose digdug.zip", "--getopenfilename", ".", "*.zip"]),
        ("yad", &["--file", TITLE, "--file-filter=Zip files | *.zip *.ZIP"]),
    ];

    impl Picker {
        /// None on Batocera too, where such a box needs a mouse.
        pub fn find() -> Option<Self> {
            if digdug_re::linux::is_batocera() {
                return None;
            }
            let path = std::env::var_os("PATH")?;
            PROGRAMS.iter().find_map(|(name, args)| {
                let program = std::env::split_paths(&path).map(|f| f.join(name)).find(|p| p.is_file())?;
                Some(Self { program, args })
            })
        }

        /// Shows the box and calls `idle` until it closes, or `idle` says to
        /// give up.
        pub fn pick(&self, mut idle: impl FnMut() -> bool) -> Option<PathBuf> {
            use std::os::unix::ffi::OsStringExt;
            let mut command = Command::new(&self.program);
            command.args(self.args).stdin(Stdio::null()).stdout(Stdio::piped());
            let mut child = match command.spawn() {
                Ok(child) => child,
                Err(e) => {
                    eprintln!("digdug: could not start {}: {e}", self.program.display());
                    return None;
                }
            };
            while let Ok(None) = child.try_wait() {
                if !idle() {
                    let _ = child.kill();
                }
            }
            let mut out = child.wait_with_output().ok()?.stdout;
            while out.last() == Some(&b'\n') {
                out.pop();
            }
            (!out.is_empty()).then(|| std::ffi::OsString::from_vec(out).into())
        }
    }

    /// Where to put the zip when there is no box to choose it in.
    pub fn where_to() -> &'static str {
        if digdug_re::linux::is_batocera() {
            "Copy digdug.zip, the MAME set (Rev 2), to /userdata/roms/mame. Then choose Look again."
        } else {
            "Put digdug.zip, the MAME set (Rev 2), in the same folder as this game. Then choose Look again."
        }
    }
}
