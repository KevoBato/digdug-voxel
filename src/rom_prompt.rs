//! Asks for `digdug.zip` on Windows when the game starts without its ROMs.
use std::ffi::c_void;
use std::path::{Path, PathBuf};

use digdug_re::menu::Presses;
use digdug_re::pad::Pads;
use digdug_re::rom::{install_zip, DigDugRoms};
use digdug_re::setup_screen::{Choice, SetupScreen, HEIGHT, WIDTH};
use minifb::{MouseButton, MouseMode, Window, WindowOptions};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
};

/// Keeps asking until a good zip is chosen, or returns None if the player
/// gives up. The ROMs are kept beside the program, so it only asks once.
/// `screen` is the size of the monitor.
pub fn ask(screen: (usize, usize)) -> Option<DigDugRoms> {
    let folder = std::env::current_exe().ok()?.parent()?.join("roms").join("extracted");
    // Whole multiples keep the letters sharp.
    let times = (screen.1 * 7 / 10 / HEIGHT).max(1);
    let (w, h) = (WIDTH * times, HEIGHT * times);
    let options = WindowOptions { scale_mode: minifb::ScaleMode::AspectRatioStretch, ..WindowOptions::default() };
    let mut window = match Window::new("Dig Dug", w, h, options) {
        Ok(window) => window,
        Err(e) => {
            eprintln!("Could not open a window to ask for digdug.zip: {e}");
            return None;
        }
    };
    window.set_position((screen.0.saturating_sub(w) / 2) as isize, (screen.1.saturating_sub(h) / 2) as isize);
    window.set_target_fps(60);

    let pads = Pads::new();
    let (mut setup, mut presses) = (SetupScreen::new(), Presses::default());
    let mut picture = vec![0u32; WIDTH * HEIGHT];
    let (mut last_mouse, mut last_click, mut way) = (None, true, 0);
    while window.is_open() {
        let pad = pads.state();
        setup.draw(pad.kind.map(|k| k.label()), &mut picture);
        window.update_with_buffer(&picture, WIDTH, HEIGHT).ok()?;

        way = pad.direction(way, 0.5);
        let held = if window.is_active() { crate::menu_keys(&window, &pad, way) } else { 0 };
        let mut choice = setup.press(presses.of(held, 1.0 / 60.0));
        let click = window.get_mouse_down(MouseButton::Left);
        let mouse = window.get_mouse_pos(MouseMode::Discard).map(|(x, y)| (x as i32, y as i32));
        // A resting mouse leaves the line to the keys.
        if let Some((x, y)) = mouse.filter(|_| mouse != last_mouse || click) {
            let at = (x / times as i32, y / times as i32);
            choice = setup.point(at, click && !last_click).or(choice);
        }
        (last_mouse, last_click) = (mouse, click);

        match choice {
            Some(Choice::Quit) => return None,
            Some(Choice::ChooseZip) => {
                if let Some(zip) = pick_zip(window.get_window_handle()) {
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
