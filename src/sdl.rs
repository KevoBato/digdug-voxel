//! Sound and controllers on Linux, through SDL 2. It works with PipeWire,
//! PulseAudio and ALSA alike, and knows how most controllers are laid out.
//!
//! The system's own SDL is used if there is one, else the AppImage's.
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::audio::{Synth, SAMPLE_RATE};
use crate::linux::Library;
use crate::pad::{self, PadKind, PadState};

const INIT_AUDIO: u32 = 0x10;
const INIT_GAMECONTROLLER: u32 = 0x2000;
const AUDIO_S16: u16 = if cfg!(target_endian = "big") { 0x9010 } else { 0x8010 };

/// `SDL_AudioSpec`.
#[repr(C)]
struct AudioSpec {
    freq: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: unsafe extern "C" fn(*mut c_void, *mut u8, c_int),
    userdata: *mut c_void,
}

type Pointer = *mut c_void;

macro_rules! sdl_functions {
    ($($name:ident: fn($($arg:ty),*) $(-> $ret:ty)?;)*) => {
        #[allow(non_snake_case)]
        struct Sdl { $($name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)* }
        impl Sdl {
            fn load(library: &Library) -> Result<Self, String> {
                // SAFETY: the types are those of the SDL 2.0.14 headers.
                Ok(Self { $($name: unsafe {
                    library.get(CStr::from_bytes_with_nul_unchecked(concat!(stringify!($name), "\0").as_bytes()))?
                },)* })
            }
        }
    };
}

sdl_functions! {
    SDL_CloseAudioDevice: fn(u32);
    SDL_GameControllerClose: fn(Pointer);
    SDL_GameControllerGetAttached: fn(Pointer) -> c_int;
    SDL_GameControllerGetAxis: fn(Pointer, c_int) -> i16;
    SDL_GameControllerGetButton: fn(Pointer, c_int) -> u8;
    SDL_GameControllerGetType: fn(Pointer) -> c_int;
    SDL_GameControllerOpen: fn(c_int) -> Pointer;
    SDL_GetError: fn() -> *const c_char;
    SDL_InitSubSystem: fn(u32) -> c_int;
    SDL_IsGameController: fn(c_int) -> c_int;
    SDL_JoystickClose: fn(Pointer);
    SDL_JoystickGetAttached: fn(Pointer) -> c_int;
    SDL_JoystickGetAxis: fn(Pointer, c_int) -> i16;
    SDL_JoystickGetButton: fn(Pointer, c_int) -> u8;
    SDL_JoystickGetDeviceInstanceID: fn(c_int) -> i32;
    SDL_JoystickGetHat: fn(Pointer, c_int) -> u8;
    SDL_JoystickGetVendor: fn(Pointer) -> u16;
    SDL_JoystickNumButtons: fn(Pointer) -> c_int;
    SDL_JoystickOpen: fn(c_int) -> Pointer;
    SDL_JoystickUpdate: fn();
    SDL_NumJoysticks: fn() -> c_int;
    SDL_OpenAudioDevice: fn(*const c_char, c_int, *const AudioSpec, *mut AudioSpec, c_int) -> u32;
    SDL_PauseAudioDevice: fn(u32, c_int);
    SDL_SetHint: fn(*const c_char, *const c_char) -> c_int;
}

impl Sdl {
    fn error(&self) -> String {
        // SAFETY: SDL always returns a nul-ended message.
        unsafe { CStr::from_ptr((self.SDL_GetError)()) }.to_string_lossy().into_owned()
    }

    /// Starts part of SDL, one at a time since threads ask for their own.
    fn start(&self, part: u32) -> Result<(), String> {
        static STARTING: Mutex<()> = Mutex::new(());
        let _one = STARTING.lock();
        // SAFETY: may be called again for the same part.
        if unsafe { (self.SDL_InitSubSystem)(part) } == 0 { Ok(()) } else { Err(self.error()) }
    }
}

fn sdl() -> Result<&'static Sdl, String> {
    static SDL: OnceLock<Result<Sdl, String>> = OnceLock::new();
    let loaded = SDL.get_or_init(|| {
        const NAME: &str = "libSDL2-2.0.so.0";
        // The AppImage has the program in `usr/bin` and this in `usr/lib`.
        let own = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.parent()?.join("lib").join(NAME)));
        let own = own.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let names = [NAME, own.as_str()];
        let mut problem = "SDL 2 is not installed".to_string();
        // Too old a one lacks some functions; then ours will do.
        for name in names.into_iter().filter(|n| !n.is_empty()) {
            match Library::open(&[name]).map(|l| Sdl::load(&l)) {
                Some(Ok(sdl)) => {
                    for (hint, value) in [
                        // Leave the signals that end the program alone.
                        (c"SDL_NO_SIGNAL_HANDLERS", c"1"),
                        // SDL has no window of ours to see in front.
                        (c"SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", c"1"),
                        // Buttons by position, on Nintendo controllers too.
                        (c"SDL_GAMECONTROLLER_USE_BUTTON_LABELS", c"0"),
                        (c"SDL_APP_NAME", c"Dig Dug"),
                    ] {
                        // SAFETY: both end in nul.
                        unsafe { (sdl.SDL_SetHint)(hint.as_ptr(), value.as_ptr()) };
                    }
                    return Ok(sdl);
                }
                Some(Err(e)) => problem = format!("SDL 2 is too old: {e}"),
                None => {}
            }
        }
        Err(problem)
    });
    loaded.as_ref().map_err(Clone::clone)
}

// ---------------------------------------------------------------- sound

/// Plays a synthesizer until dropped.
pub(crate) struct Player {
    sdl: &'static Sdl,
    device: u32,
    /// Belongs to the sound thread until the device is closed.
    synth: *mut Synth,
}

impl Player {
    pub(crate) fn new(synth: Synth) -> Result<Self, String> {
        let sdl = sdl()?;
        sdl.start(INIT_AUDIO)?;
        let synth = Box::into_raw(Box::new(synth));
        let wanted = AudioSpec {
            freq: SAMPLE_RATE as c_int,
            format: AUDIO_S16,
            channels: 1,
            silence: 0,
            samples: 512,
            padding: 0,
            size: 0,
            callback: play,
            userdata: synth.cast(),
        };
        // SAFETY: `synth` lives until `drop` has closed the device. No changes
        // are allowed, so SDL converts to whatever the system plays.
        unsafe {
            let device = (sdl.SDL_OpenAudioDevice)(std::ptr::null(), 0, &wanted, std::ptr::null_mut(), 0);
            if device == 0 {
                drop(Box::from_raw(synth));
                return Err(sdl.error());
            }
            (sdl.SDL_PauseAudioDevice)(device, 0);
            Ok(Self { sdl, device, synth })
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: closing waits for `play` to finish, so nothing uses it after.
        unsafe {
            (self.sdl.SDL_CloseAudioDevice)(self.device);
            drop(Box::from_raw(self.synth));
        }
    }
}

unsafe extern "C" fn play(synth: *mut c_void, out: *mut u8, bytes: c_int) {
    // SAFETY: SDL gives an aligned buffer of whole samples, and only this
    // thread uses the synthesizer.
    let out = std::slice::from_raw_parts_mut(out.cast::<i16>(), bytes.max(0) as usize / 2);
    (*synth.cast::<Synth>()).fill(out);
}

// ---------------------------------------------------------- controllers

const SEARCH_EVERY: Duration = Duration::from_millis(1000);

/// SDL's buttons in its own order; the fifth is the maker's.
const BUTTONS: [u32; 15] = [
    pad::A, pad::B, pad::X, pad::Y, pad::BACK, 0, pad::START, pad::L3, pad::R3, pad::LB, pad::RB, pad::UP,
    pad::DOWN, pad::LEFT, pad::RIGHT,
];

struct Pad {
    id: i32,
    device: Pointer,
    /// None if SDL doesn't know its layout, as with some arcade sticks.
    known: Option<PadKind>,
    last: u32,
}

/// Reads every controller and reports the one in use: the first, until a
/// button is pressed on another.
pub(crate) struct Reader {
    sdl: &'static Sdl,
    pads: Vec<Pad>,
    /// Devices that are no use, such as pedals.
    ignored: Vec<i32>,
    chosen: Chosen,
    searched: Option<Instant>,
}

impl Reader {
    pub(crate) fn new() -> Result<Self, String> {
        let sdl = sdl()?;
        sdl.start(INIT_GAMECONTROLLER)?;
        Ok(Self { sdl, pads: Vec::new(), ignored: Vec::new(), chosen: Chosen::default(), searched: None })
    }

    pub(crate) fn read(&mut self) -> PadState {
        let sdl = self.sdl;
        // SAFETY: every device was opened by `search` and not yet closed.
        unsafe { (sdl.SDL_JoystickUpdate)() };
        self.pads.retain(|p| {
            let here = unsafe { p.attached(sdl) };
            if !here {
                unsafe { p.close(sdl) };
            }
            here
        });
        if self.searched.map_or(true, |t| t.elapsed() >= SEARCH_EVERY) {
            self.searched = Some(Instant::now());
            self.search();
        }
        let mut now = Vec::with_capacity(self.pads.len());
        for p in &mut self.pads {
            let state = unsafe { p.read(sdl) };
            let pressed = state.buttons & !p.last != 0;
            p.last = state.buttons;
            now.push((p.id, p.known.is_some(), pressed));
        }
        let Some(id) = self.chosen.pick(&now) else { return PadState::default() };
        self.pads.iter().find(|p| p.id == id).map_or_else(PadState::default, |p| unsafe { p.read(sdl) })
    }

    fn search(&mut self) {
        let sdl = self.sdl;
        // SAFETY: SDL checks the numbers, which may change at any time.
        unsafe {
            for i in 0..(sdl.SDL_NumJoysticks)() {
                let id = (sdl.SDL_JoystickGetDeviceInstanceID)(i);
                if id < 0 || self.ignored.contains(&id) || self.pads.iter().any(|p| p.id == id) {
                    continue;
                }
                if (sdl.SDL_IsGameController)(i) != 0 {
                    let device = (sdl.SDL_GameControllerOpen)(i);
                    if !device.is_null() {
                        let known = Some(kind_of((sdl.SDL_GameControllerGetType)(device)));
                        self.pads.push(Pad { id, device, known, last: 0 });
                    }
                    continue;
                }
                let device = (sdl.SDL_JoystickOpen)(i);
                if device.is_null() {
                    continue;
                }
                if (sdl.SDL_JoystickNumButtons)(device) < 8 {
                    (sdl.SDL_JoystickClose)(device);
                    self.ignored.push(id);
                } else {
                    self.pads.push(Pad { id, device, known: None, last: 0 });
                }
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: each is open and closed once.
        self.pads.iter().for_each(|p| unsafe { p.close(self.sdl) });
    }
}

impl Pad {
    unsafe fn attached(&self, sdl: &Sdl) -> bool {
        let ask = if self.known.is_some() { sdl.SDL_GameControllerGetAttached } else { sdl.SDL_JoystickGetAttached };
        ask(self.device) != 0
    }

    unsafe fn close(&self, sdl: &Sdl) {
        let close = if self.known.is_some() { sdl.SDL_GameControllerClose } else { sdl.SDL_JoystickClose };
        close(self.device);
    }

    unsafe fn read(&self, sdl: &Sdl) -> PadState {
        let Some(kind) = self.known else { return self.read_unknown(sdl) };
        let held = |i: usize| (sdl.SDL_GameControllerGetButton)(self.device, i as c_int) != 0;
        let mut buttons = BUTTONS.iter().enumerate().filter(|(i, _)| held(*i)).map(|(_, b)| b).sum();
        let axis = |i| (sdl.SDL_GameControllerGetAxis)(self.device, i);
        for (i, bit) in [(4, pad::LT), (5, pad::RT)] {
            if axis(i) > 7700 {
                buttons |= bit;
            }
        }
        PadState {
            kind: Some(kind),
            buttons,
            left: (stick(axis(0)), -stick(axis(1))),
            right: (stick(axis(2)), -stick(axis(3))),
        }
    }

    unsafe fn read_unknown(&self, sdl: &Sdl) -> PadState {
        let kind = match (sdl.SDL_JoystickGetVendor)(self.device) {
            0x054C => PadKind::PlayStation,
            0x057E => PadKind::Nintendo,
            _ => PadKind::Other,
        };
        let held = |i: &u32| (sdl.SDL_JoystickGetButton)(self.device, *i as c_int) != 0;
        let bits = (0..12).filter(held).map(|i| 1 << i).sum();
        let hat = (sdl.SDL_JoystickGetHat)(self.device, 0);
        let axis = |i| stick((sdl.SDL_JoystickGetAxis)(self.device, i));
        PadState {
            kind: Some(kind),
            buttons: pad::joystick_buttons(kind, bits) | hat_bits(hat),
            left: (axis(0), -axis(1)),
            // Which axes a right stick uses is anyone's guess.
            right: (0.0, 0.0),
        }
    }
}

fn stick(v: i16) -> f32 {
    (f32::from(v) / 32767.0).max(-1.0)
}

/// SDL's hat: up, right, down and left from the lowest bit.
fn hat_bits(hat: u8) -> u32 {
    let ways = [pad::UP, pad::RIGHT, pad::DOWN, pad::LEFT];
    ways.iter().enumerate().filter(|(i, _)| hat & (1 << i) != 0).map(|(_, b)| b).sum()
}

fn kind_of(sdl_type: c_int) -> PadKind {
    match sdl_type {
        1 | 2 => PadKind::Xbox,
        3 | 4 | 7 => PadKind::PlayStation,
        5 | 11..=13 => PadKind::Nintendo,
        _ => PadKind::Other,
    }
}

/// Which controller is in use.
#[derive(Default)]
struct Chosen {
    id: Option<i32>,
    /// It was unplugged. The next one must be picked up on purpose, so the
    /// game notices and pauses.
    lost: bool,
}

impl Chosen {
    /// `now` has each controller's number, whether its layout is known, and
    /// whether a button on it was just pressed.
    fn pick(&mut self, now: &[(i32, bool, bool)]) -> Option<i32> {
        if self.id.is_some_and(|id| !now.iter().any(|p| p.0 == id)) {
            *self = Self { id: None, lost: true };
            return None;
        }
        let in_use = now.iter().any(|p| Some(p.0) == self.id && p.2);
        let taken_up = now.iter().find(|p| p.2 && !in_use);
        let first = now.iter().find(|p| p.1 && self.id.is_none() && !self.lost);
        if let Some(p) = taken_up.or(first) {
            *self = Self { id: Some(p.0), lost: false };
        }
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_controller_in_use_is_the_last_one_pressed() {
        let mut c = Chosen::default();
        assert_eq!(c.pick(&[]), None);
        assert_eq!(c.pick(&[(1, false, false), (2, true, false), (3, true, false)]), Some(2));
        assert_eq!(c.pick(&[(1, false, true), (2, true, false), (3, true, false)]), Some(1));
        // Pressed together, the one in use keeps its place.
        assert_eq!(c.pick(&[(1, false, true), (2, true, true)]), Some(1));
    }

    #[test]
    fn unplugging_is_noticed_even_with_another_connected() {
        let mut c = Chosen::default();
        c.pick(&[(1, true, false), (2, true, false)]);
        assert_eq!(c.pick(&[(2, true, false)]), None);
        assert_eq!(c.pick(&[(2, true, false)]), None);
        assert_eq!(c.pick(&[(2, true, true)]), Some(2));
    }

    #[test]
    fn hats_and_kinds_are_understood() {
        assert_eq!(hat_bits(0), 0);
        assert_eq!(hat_bits(1), pad::UP);
        assert_eq!(hat_bits(2 | 4), pad::RIGHT | pad::DOWN);
        assert_eq!(kind_of(7), PadKind::PlayStation);
        assert_eq!(stick(i16::MIN), -1.0);
    }

    /// Plays a made-up controller of SDL's own through the reader.
    #[test]
    fn a_controller_is_read_and_its_unplugging_noticed() {
        let mut reader = match Reader::new() {
            Ok(reader) => reader,
            Err(e) => return eprintln!("skipped: {e}"),
        };
        let library = Library::open(&["libSDL2-2.0.so.0"]).unwrap();
        // SAFETY: the types are those of the SDL headers.
        unsafe {
            type Set<T> = unsafe extern "C" fn(Pointer, c_int, T) -> c_int;
            let attach: unsafe extern "C" fn(c_int, c_int, c_int, c_int) -> c_int =
                library.get(c"SDL_JoystickAttachVirtual").unwrap();
            let detach: unsafe extern "C" fn(c_int) -> c_int = library.get(c"SDL_JoystickDetachVirtual").unwrap();
            let set_button: Set<u8> = library.get(c"SDL_JoystickSetVirtualButton").unwrap();
            let set_axis: Set<i16> = library.get(c"SDL_JoystickSetVirtualAxis").unwrap();
            let index = attach(1, 6, 15, 0);
            if index < 0 {
                return eprintln!("skipped: {}", reader.sdl.error());
            }
            let id = (reader.sdl.SDL_JoystickGetDeviceInstanceID)(index);
            let device = (reader.sdl.SDL_JoystickOpen)(index);
            reader.read();
            set_button(device, 0, 1);
            set_axis(device, 1, -32768);
            let pad = reader.read();
            assert_eq!(pad.buttons & pad::A, pad::A, "{pad:?}");
            assert!(pad.kind.is_some() && pad.left.1 > 0.99, "up is positive: {pad:?}");
            set_button(device, 0, 0);
            set_button(device, 6, 1);
            assert_eq!(reader.read().buttons & (pad::A | pad::START), pad::START);
            (reader.sdl.SDL_JoystickClose)(device);
            let here = (0..(reader.sdl.SDL_NumJoysticks)())
                .find(|i| (reader.sdl.SDL_JoystickGetDeviceInstanceID)(*i) == id);
            detach(here.unwrap());
            assert_eq!(reader.read().kind, None);
        }
    }
}
