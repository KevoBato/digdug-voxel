//! What the iPhone app (`ios/main.m`) and the Android app (`android/bridge.c`)
//! call. `ios/digdug.h` declares the same. Only one call may run at a time,
//! except `dd_sound`.
use std::ffi::{c_char, CStr};
use std::path::{Path, PathBuf};

use crate::audio::Synth;
use crate::gpu::Gpu;
use crate::mobile::{Game, Input};
use crate::modes::{ModeRenderer, ViewMode};
use crate::pad::{PadKind, PadState};
use crate::rom::{install_zip, DigDugRoms};
use crate::scene::{synthetic_scene, H, W};

const ROMS: &str = "roms/extracted";

pub struct App {
    game: Game,
    gpu: Option<Gpu>,
}

#[repr(C)]
pub struct DdInput {
    buttons: u32,
    /// 0 for touch, then `PadKind` in order.
    pad: u32,
    left: [f32; 2],
    right: [f32; 2],
    tapped: u32,
    tap: [i32; 2],
    insets: [u32; 4],
}

/// Copies `text` into `out`, cut to fit and ended with a nul.
unsafe fn tell(text: &str, out: *mut c_char, size: usize) {
    if size == 0 {
        return;
    }
    let mut n = text.len().min(size - 1);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    std::ptr::copy_nonoverlapping(text.as_ptr(), out.cast(), n);
    *out.add(n) = 0;
}

unsafe fn path(text: *const c_char) -> PathBuf {
    PathBuf::from(CStr::from_ptr(text).to_string_lossy().into_owned())
}

/// Starts the game with the ROMs in the app or in `folder`, the app's own
/// documents. Null, with the reason in `error`, without them.
///
/// # Safety
/// `folder` must be a C string and `error` hold `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn dd_open(folder: *const c_char, error: *mut c_char, size: usize) -> *mut App {
    let folder = path(folder);
    let log = folder.join("crash.txt");
    std::panic::set_hook(Box::new(move |why| {
        eprintln!("{why}");
        let _ = std::fs::write(&log, why.to_string());
    }));
    // ROMs are looked for in the current folder first, then inside the app.
    let _ = std::env::set_current_dir(&folder);
    match DigDugRoms::load_from_extracted_dir(Path::new(ROMS)) {
        Ok(roms) => Box::into_raw(Box::new(App { game: Game::new(roms, &folder), gpu: None })),
        Err(e) => {
            tell(&e, error, size);
            std::ptr::null_mut()
        }
    }
}

/// Takes the ROMs out of the zip file at `zip` for `dd_open` to find.
///
/// # Safety
/// As for `dd_open`; `zip` must be a C string.
#[no_mangle]
pub unsafe extern "C" fn dd_install_zip(
    zip: *const c_char, folder: *const c_char, error: *mut c_char, size: usize,
) -> bool {
    let done = std::fs::read(path(zip))
        .map_err(|e| format!("Could not read the file: {e}"))
        .and_then(|bytes| install_zip(&bytes, &path(folder).join(ROMS)));
    done.inspect_err(|e| tell(e, error, size)).is_ok()
}

/// Runs and draws one frame. Returns 1 while a game is on, plus 2 while the
/// menu is open, or -1 with a reason in `error` if drawing can't start.
///
/// # Safety
/// `app` must come from `dd_open`, and an OpenGL ES 3.0 context must be
/// current, the same one every time, with its screen bound.
#[no_mangle]
pub unsafe extern "C" fn dd_frame(
    app: *mut App, input: *const DdInput, dt: f32, w: u32, h: u32, error: *mut c_char, size: usize,
) -> i32 {
    let (app, i) = (&mut *app, &*input);
    if app.gpu.is_none() {
        match Gpu::current() {
            Ok(gpu) => app.gpu = Some(gpu),
            Err(e) => {
                tell(&e, error, size);
                return -1;
            }
        }
    }
    let kind = match i.pad {
        1 => Some(PadKind::Xbox),
        2 => Some(PadKind::PlayStation),
        3 => Some(PadKind::Nintendo),
        4 => Some(PadKind::Other),
        _ => None,
    };
    let input = Input {
        pad: PadState { kind, buttons: i.buttons, left: i.left.into(), right: i.right.into() },
        tap: (i.tapped != 0).then_some(i.tap.into()),
        insets: i.insets.map(|n| n as usize),
    };
    app.game.update(&input, dt, (w as usize, h as usize));
    if let Some(gpu) = app.gpu.as_mut() {
        app.game.draw(gpu);
    }
    i32::from(app.game.playing()) | i32::from(app.game.menu_open()) << 1
}

/// Call when the system took the OpenGL context away, before drawing in a new one.
///
/// # Safety
/// `app` must come from `dd_open`.
#[no_mangle]
pub unsafe extern "C" fn dd_lost(app: *mut App) {
    (*app).gpu = None;
    (*app).game.redraw();
}

/// Call when the app leaves the screen.
///
/// # Safety
/// `app` must come from `dd_open`.
#[no_mangle]
pub unsafe extern "C" fn dd_pause(app: *mut App) {
    (*app).game.pause();
}

/// The game's sound, for `dd_sound`. Ask for it once.
///
/// # Safety
/// `app` must come from `dd_open`.
#[no_mangle]
pub unsafe extern "C" fn dd_synth(app: *mut App) -> *mut Synth {
    Box::into_raw(Box::new((*app).game.synth()))
}

/// Writes the next `count` samples, mono at 44100 Hz. For the audio thread.
///
/// # Safety
/// `synth` must come from `dd_synth` and be used by one thread at a time;
/// `out` must hold `count` samples.
#[no_mangle]
pub unsafe extern "C" fn dd_sound(synth: *mut Synth, out: *mut f32, count: u32) {
    let mut left = std::slice::from_raw_parts_mut(out, count as usize);
    let mut some = [0i16; 512];
    while !left.is_empty() {
        let (now, later) = left.split_at_mut(left.len().min(some.len()));
        let samples = &mut some[..now.len()];
        (*synth).fill(samples);
        for (o, s) in now.iter_mut().zip(samples) {
            *o = f32::from(*s) / 32768.0;
        }
        left = later;
    }
}

/// Draws a made-up level without ROMs, to check drawing in the simulator.
///
/// # Safety
/// As for `dd_frame`.
#[no_mangle]
pub unsafe extern "C" fn dd_draw_test(w: u32, h: u32, error: *mut c_char, size: usize) -> bool {
    let mut gpu = match Gpu::current() {
        Ok(gpu) => gpu,
        Err(e) => {
            tell(&e, error, size);
            return false;
        }
    };
    let scene = synthetic_scene();
    let mut r = ModeRenderer::new(ViewMode::ThirdPerson);
    r.set_max_size(7680, 7680);
    r.set_output_size(w as usize, h as usize);
    let (terrain, plan) = r.plan_for_gpu(&scene, None, 1.0, 1.0 / 60.0);
    gpu.draw_3d(terrain, &plan, &scene.bg[..W * H]);
    true
}
