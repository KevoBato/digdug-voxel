//! Asks for `digdug.zip` on Windows when the game starts without its ROMs.
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use digdug_re::rom::{install_zip, DigDugRoms};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{TASKDIALOGCONFIG, TASKDIALOG_BUTTON, TDCBF_CLOSE_BUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDOK, MB_ICONINFORMATION, MB_OKCANCEL};

const CHOOSE: i32 = 100;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Keeps asking until a good zip is chosen, or returns None if the player
/// gives up. The ROMs are kept beside the program, so it only asks once.
pub fn ask() -> Option<DigDugRoms> {
    let folder = std::env::current_exe().ok()?.parent()?.join("roms").join("extracted");
    let mut heading = "Dig Dug needs your arcade ROMs";
    let mut text = "Choose your digdug.zip (the MAME set, Rev 2) to begin. You only need to do this once.".to_string();
    while choose_pressed(heading, &text) {
        let Some(zip) = pick_zip() else { continue };
        match install(&zip, &folder) {
            Ok(roms) => return Some(roms),
            Err(e) => (heading, text) = ("That file didn't work", e),
        }
    }
    None
}

fn install(zip: &Path, folder: &Path) -> Result<DigDugRoms, String> {
    let bytes = std::fs::read(zip).map_err(|e| format!("Could not read the file: {e}"))?;
    install_zip(&bytes, folder)?;
    DigDugRoms::load_from_extracted_dir(folder)
}

/// Shows the message with a "Choose digdug.zip" button. True if pressed.
fn choose_pressed(heading: &str, text: &str) -> bool {
    type TaskDialog =
        unsafe extern "system" fn(*const TASKDIALOGCONFIG, *mut i32, *mut i32, *mut i32) -> i32;
    let (title, choose) = (wide("Dig Dug"), wide("Choose digdug.zip"));
    let (heading_w, text_w) = (wide(heading), wide(text));
    let buttons = [TASKDIALOG_BUTTON { nButtonID: CHOOSE, pszButtonText: choose.as_ptr() }];
    // SAFETY: every string and the buttons outlive the calls, and the type
    // matches the documented TaskDialogIndirect.
    unsafe {
        let mut config: TASKDIALOGCONFIG = std::mem::zeroed();
        config.cbSize = std::mem::size_of::<TASKDIALOGCONFIG>() as u32;
        config.dwCommonButtons = TDCBF_CLOSE_BUTTON;
        config.pszWindowTitle = title.as_ptr();
        config.pszMainInstruction = heading_w.as_ptr();
        config.pszContent = text_w.as_ptr();
        config.cButtons = 1;
        config.pButtons = buttons.as_ptr();
        config.nDefaultButton = CHOOSE;
        // Looked up by name, as the oldest dialog library lacks it.
        let library = LoadLibraryW(wide("comctl32.dll").as_ptr());
        if !library.is_null() {
            if let Some(found) = GetProcAddress(library, c"TaskDialogIndirect".as_ptr().cast()) {
                let show: TaskDialog = std::mem::transmute(found);
                let mut pressed = 0;
                if show(&config, &mut pressed, null_mut(), null_mut()) == 0 {
                    return pressed == CHOOSE;
                }
            }
        }
        let plain = wide(&format!("{heading}\n\n{text}\n\nPress OK to choose the file."));
        MessageBoxW(null_mut(), plain.as_ptr(), title.as_ptr(), MB_ICONINFORMATION | MB_OKCANCEL) == IDOK
    }
}

fn pick_zip() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let (title, filter) = (wide("Choose digdug.zip"), wide("Zip files\0*.zip\0"));
    let mut file = vec![0u16; 32768];
    // SAFETY: the buffers outlive the call and `nMaxFile` is the real size.
    let chosen = unsafe {
        let mut open: OPENFILENAMEW = std::mem::zeroed();
        open.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        open.lpstrFilter = filter.as_ptr();
        open.lpstrFile = file.as_mut_ptr();
        open.nMaxFile = file.len() as u32;
        open.lpstrTitle = title.as_ptr();
        open.lpstrInitialDir = null();
        open.Flags = OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR;
        GetOpenFileNameW(&mut open) != 0
    };
    let end = file.iter().position(|c| *c == 0)?;
    chosen.then(|| std::ffi::OsString::from_wide(&file[..end]).into())
}
