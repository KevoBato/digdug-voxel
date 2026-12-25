//! Game controllers.
//!
//! A small thread reads the controller, since asking Windows about one that
//! isn't there can take milliseconds. Xbox-style controllers (and Steam
//! Input's) come through XInput; others, such as PlayStation ones, through
//! Windows' joystick interface. On Linux they all come through SDL.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const A: u32 = 1 << 0;
pub const B: u32 = 1 << 1;
pub const X: u32 = 1 << 2;
pub const Y: u32 = 1 << 3;
pub const LB: u32 = 1 << 4;
pub const RB: u32 = 1 << 5;
pub const LT: u32 = 1 << 6;
pub const RT: u32 = 1 << 7;
pub const BACK: u32 = 1 << 8;
pub const START: u32 = 1 << 9;
pub const L3: u32 = 1 << 10;
pub const R3: u32 = 1 << 11;
pub const UP: u32 = 1 << 12;
pub const DOWN: u32 = 1 << 13;
pub const LEFT: u32 = 1 << 14;
pub const RIGHT: u32 = 1 << 15;

/// What a controller is doing. Buttons are named as on an Xbox one, by
/// position. Sticks run from -1 to 1, right and up being positive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PadState {
    pub kind: Option<PadKind>,
    pub buttons: u32,
    pub left: (f32, f32),
    pub right: (f32, f32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadKind {
    Xbox,
    PlayStation,
    Nintendo,
    Other,
}

impl PadKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Xbox => "XBOX",
            Self::PlayStation => "PLAYSTATION",
            Self::Nintendo => "NINTENDO",
            Self::Other => "GENERIC",
        }
    }
}

impl PadState {
    pub fn held(&self, buttons: u32) -> bool {
        self.buttons & buttons != 0
    }

    /// The one way the cross or left stick points, as `UP`, `DOWN`, `LEFT`
    /// or `RIGHT`, or 0. The game knows no diagonals, so between two ways it
    /// keeps to the axis of `last` until the other clearly wins.
    pub fn direction(&self, last: u32, dead_zone: f32) -> u32 {
        let axis = |minus, plus| i32::from(self.held(plus)) - i32::from(self.held(minus));
        let cross = (axis(LEFT, RIGHT) as f32, axis(DOWN, UP) as f32);
        let (x, y) = if cross != (0.0, 0.0) { cross } else { self.left };
        if x.hypot(y) < dead_zone.max(0.05) {
            return 0;
        }
        let across = match last {
            LEFT | RIGHT => x.abs() * 1.3 >= y.abs(),
            UP | DOWN => x.abs() > y.abs() * 1.3,
            _ => x.abs() > y.abs(),
        };
        match across {
            true if x < 0.0 => LEFT,
            true => RIGHT,
            false if y < 0.0 => DOWN,
            false => UP,
        }
    }
}

/// Reads controllers in the background until dropped.
pub struct Pads {
    state: Arc<Mutex<PadState>>,
    running: Arc<AtomicBool>,
}

impl Default for Pads {
    fn default() -> Self {
        Self::new()
    }
}

impl Pads {
    pub fn new() -> Self {
        let state = Arc::new(Mutex::new(PadState::default()));
        let running = Arc::new(AtomicBool::new(true));
        #[cfg(windows)]
        {
            let (state, running) = (state.clone(), running.clone());
            std::thread::spawn(move || {
                let mut reader = windows::Reader::default();
                while running.load(Ordering::Relaxed) {
                    let now = reader.read();
                    if let Ok(mut s) = state.lock() {
                        *s = now;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
            });
        }
        #[cfg(target_os = "linux")]
        {
            let (state, running) = (state.clone(), running.clone());
            std::thread::spawn(move || {
                let mut reader = match crate::sdl::Reader::new() {
                    Ok(reader) => reader,
                    Err(e) => return eprintln!("digdug: no controllers: {e}"),
                };
                while running.load(Ordering::Relaxed) {
                    let now = reader.read();
                    if let Ok(mut s) = state.lock() {
                        *s = now;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
            });
        }
        Self { state, running }
    }

    pub fn state(&self) -> PadState {
        self.state.lock().map(|s| *s).unwrap_or_default()
    }
}

impl Drop for Pads {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
    }
}

/// Buttons in the order most controllers number them, for each maker.
pub fn joystick_buttons(kind: PadKind, bits: u32) -> u32 {
    let faces = match kind {
        PadKind::Nintendo => [A, B, X, Y],
        _ => [X, A, B, Y],
    };
    let rest = [LB, RB, LT, RT, BACK, START, L3, R3];
    let order = faces.into_iter().chain(rest).enumerate();
    order.filter(|(i, _)| bits & (1 << i) != 0).map(|(_, b)| b).sum()
}

/// A joystick's hat, in hundredths of a degree clockwise from up.
pub fn hat_buttons(angle: u32) -> u32 {
    if angle >= 36_000 {
        return 0;
    }
    [UP, UP | RIGHT, RIGHT, DOWN | RIGHT, DOWN, DOWN | LEFT, LEFT, UP | LEFT][((angle + 2250) / 4500 % 8) as usize]
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Media::Multimedia::{joyGetDevCapsW, joyGetNumDevs, joyGetPosEx, JOYCAPSW, JOYINFOEX};
    use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};

    /// Buttons, axes and hat: `JOY_RETURNALL`.
    const RETURN_ALL: u32 = 0xFF;
    const SEARCH_EVERY: Duration = Duration::from_millis(1500);

    enum Source {
        XInput(u32),
        Joystick { id: u32, kind: PadKind, caps: JOYCAPSW, trusted: bool },
    }

    #[derive(Default)]
    pub struct Reader {
        source: Option<Source>,
        searched: Option<Instant>,
    }

    impl Reader {
        pub fn read(&mut self) -> PadState {
            let state = match &mut self.source {
                Some(Source::XInput(slot)) => xinput(*slot),
                Some(Source::Joystick { id, kind, caps, trusted }) => joystick(*id, *kind, caps).map(|s| {
                    // Pedals and other odd devices can rest off centre, so
                    // an unknown one counts from its first button press.
                    *trusted |= s.buttons != 0;
                    if *trusted { s } else { PadState::default() }
                }),
                None => None,
            };
            if let Some(state) = state {
                if state.kind == Some(PadKind::Xbox) || !self.search_due() {
                    return state;
                }
                // An Xbox controller plugged in later takes over.
                if let Some(slot) = (0..4).find(|s| xinput(*s).is_some()) {
                    self.source = Some(Source::XInput(slot));
                }
                return state;
            }
            self.source = None;
            if self.search_due() {
                self.source = find();
            }
            PadState::default()
        }

        fn search_due(&mut self) -> bool {
            let due = self.searched.map_or(true, |t| t.elapsed() >= SEARCH_EVERY);
            if due {
                self.searched = Some(Instant::now());
            }
            due
        }
    }

    fn find() -> Option<Source> {
        if let Some(slot) = (0..4).find(|s| xinput(*s).is_some()) {
            return Some(Source::XInput(slot));
        }
        // SAFETY: plain queries; `caps` is a valid buffer of the given size.
        for id in 0..unsafe { joyGetNumDevs() }.min(16) {
            let mut caps: JOYCAPSW = unsafe { std::mem::zeroed() };
            let size = std::mem::size_of::<JOYCAPSW>() as u32;
            if unsafe { joyGetDevCapsW(id as usize, &mut caps, size) } != 0 || caps.wNumButtons < 8 {
                continue;
            }
            let kind = match caps.wMid {
                0x054C => PadKind::PlayStation,
                0x057E => PadKind::Nintendo,
                _ => PadKind::Other,
            };
            if joystick(id, kind, &caps).is_some() {
                return Some(Source::Joystick { id, kind, caps, trusted: kind != PadKind::Other });
            }
        }
        None
    }

    fn xinput(slot: u32) -> Option<PadState> {
        // SAFETY: `s` is a valid XINPUT_STATE to fill in.
        let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
        if unsafe { XInputGetState(slot, &mut s) } != 0 {
            return None;
        }
        let g = s.Gamepad;
        let order = [UP, DOWN, LEFT, RIGHT, START, BACK, L3, R3, LB, RB, 0, 0, A, B, X, Y];
        let bits = order.iter().enumerate().filter(|(i, _)| g.wButtons & (1 << i) != 0);
        let mut buttons: u32 = bits.map(|(_, b)| b).sum();
        for (pull, bit) in [(g.bLeftTrigger, LT), (g.bRightTrigger, RT)] {
            if pull > 60 {
                buttons |= bit;
            }
        }
        let axis = |v: i16| (f32::from(v) / 32767.0).max(-1.0);
        Some(PadState {
            kind: Some(PadKind::Xbox),
            buttons,
            left: (axis(g.sThumbLX), axis(g.sThumbLY)),
            right: (axis(g.sThumbRX), axis(g.sThumbRY)),
        })
    }

    fn joystick(id: u32, kind: PadKind, caps: &JOYCAPSW) -> Option<PadState> {
        // SAFETY: `info` is valid and carries its own size, as required.
        let mut info: JOYINFOEX = unsafe { std::mem::zeroed() };
        info.dwSize = std::mem::size_of::<JOYINFOEX>() as u32;
        info.dwFlags = RETURN_ALL;
        if unsafe { joyGetPosEx(id, &mut info) } != 0 {
            return None;
        }
        let axis = |v: u32, lo: u32, hi: u32| {
            if hi <= lo {
                return 0.0;
            }
            ((v as f32 - lo as f32) / (hi - lo) as f32 * 2.0 - 1.0).clamp(-1.0, 1.0)
        };
        // PlayStation controllers have the right stick on Z and R, most
        // others too. Down is positive here.
        Some(PadState {
            kind: Some(kind),
            buttons: joystick_buttons(kind, info.dwButtons) | hat_buttons(info.dwPOV),
            left: (axis(info.dwXpos, caps.wXmin, caps.wXmax), -axis(info.dwYpos, caps.wYmin, caps.wYmax)),
            right: (axis(info.dwZpos, caps.wZmin, caps.wZmax), -axis(info.dwRpos, caps.wRmin, caps.wRmax)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stick(x: f32, y: f32) -> PadState {
        PadState { left: (x, y), ..Default::default() }
    }

    #[test]
    fn stick_gives_one_way_and_ignores_drift() {
        assert_eq!(stick(0.2, -0.1).direction(0, 0.35), 0);
        assert_eq!(stick(0.9, 0.3).direction(0, 0.35), RIGHT);
        assert_eq!(stick(-0.1, -0.8).direction(0, 0.35), DOWN);
    }

    #[test]
    fn a_diagonal_keeps_the_way_already_going() {
        assert_eq!(stick(0.6, 0.7).direction(RIGHT, 0.35), RIGHT);
        assert_eq!(stick(0.7, 0.6).direction(UP, 0.35), UP);
        assert_eq!(stick(0.4, 0.8).direction(RIGHT, 0.35), UP);
    }

    #[test]
    fn the_cross_wins_over_the_stick() {
        let pad = PadState { buttons: LEFT, left: (1.0, 0.0), ..Default::default() };
        assert_eq!(pad.direction(0, 0.35), LEFT);
    }

    #[test]
    fn playstation_buttons_match_by_position() {
        // Cross is button 2, Options is button 10.
        assert_eq!(joystick_buttons(PadKind::PlayStation, 0b10), A);
        assert_eq!(joystick_buttons(PadKind::PlayStation, 1 << 9), START);
        assert_eq!(joystick_buttons(PadKind::Nintendo, 0b1), A);
        assert_eq!(hat_buttons(0), UP);
        assert_eq!(hat_buttons(9_000), RIGHT);
        assert_eq!(hat_buttons(31_500), UP | LEFT);
        assert_eq!(hat_buttons(0xFFFF), 0);
    }

    #[test]
    fn looking_for_controllers_does_not_crash() {
        let pads = Pads::new();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let _ = pads.state();
    }
}
