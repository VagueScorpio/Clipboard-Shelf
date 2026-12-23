//! Lets the user choose a file to open or save.
//!
//! The file dialog loads many megabytes of Windows code and add-ons of other
//! programs, and they would stay until the app exits. So a second, short-lived
//! copy of this exe shows it and prints the chosen path. That also keeps the
//! add-ons away from the data key, and a lock can simply end that copy.

use crate::lock;
use crate::win::{while_prompting, wide};
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::mem::zeroed;
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::{Command, ExitCode, Stdio};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, WAIT_OBJECT_0};
use windows_sys::Win32::System::Threading::INFINITE;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The first argument of the second copy.
pub const FLAG: &str = "--choose-file";
const SAVE: &str = "save";
const OPEN: &str = "open";

/// Asks where to save. `name` is the suggestion.
pub fn choose_new(owner: HWND, name: &str) -> io::Result<Option<PathBuf>> {
    choose(owner, SAVE, name)
}

/// Asks which file to read.
pub fn choose_existing(owner: HWND) -> io::Result<Option<PathBuf>> {
    choose(owner, OPEN, "")
}

fn choose(owner: HWND, kind: &str, name: &str) -> io::Result<Option<PathBuf>> {
    while_prompting(|| {
        let mut helper = Command::new(std::env::current_exe()?)
            .args([FLAG, kind, &(owner as usize).to_string(), name])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        unsafe { EnableWindow(owner, 0) };
        if !wait(helper.as_raw_handle()) {
            let _ = helper.kill();
        }
        let status = helper.wait();
        unsafe {
            EnableWindow(owner, 1);
            SetForegroundWindow(owner);
        }
        let mut path = String::new();
        if let Some(mut output) = helper.stdout.take() {
            output.read_to_string(&mut path)?;
        }
        Ok((status?.success() && !path.is_empty()).then(|| PathBuf::from(path)))
    })
}

/// Handles messages until the helper ends. False: it must be ended, because the
/// app locks or exits.
fn wait(helper: *mut core::ffi::c_void) -> bool {
    unsafe {
        let mut message: MSG = zeroed();
        loop {
            let reason =
                MsgWaitForMultipleObjectsEx(1, &helper, INFINITE, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            if reason == WAIT_OBJECT_0 {
                return true;
            }
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if message.message == WM_QUIT {
                    PostQuitMessage(message.wParam as i32);
                    return false;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
                if lock::is_pending() {
                    return false;
                }
            }
        }
    }
}

/// The second copy: shows the dialog and prints the path. `args` come after
/// `FLAG`.
pub fn run_helper(args: &[OsString]) -> ExitCode {
    let [kind, owner, name] = args else {
        return ExitCode::FAILURE;
    };
    let owner = owner.to_str().and_then(|owner| owner.parse().ok());
    let path = ask(kind == SAVE, owner.unwrap_or(0), &name.to_string_lossy());
    match path {
        Some(path) if io::stdout().write_all(path.as_bytes()).is_ok() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

fn ask(is_save: bool, owner: usize, name: &str) -> Option<String> {
    let title = wide(if is_save {
        "Export snippets"
    } else {
        "Import snippets"
    });
    let filter = wide("Snippets (*.json)\0*.json\0All files\0*.*\0");
    let extension = wide("json");
    let mut path = vec![0u16; 32768];
    let name = wide(name);
    path[..name.len()].copy_from_slice(&name);
    let chosen = unsafe {
        let mut dialog: OPENFILENAMEW = zeroed();
        dialog.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        dialog.hwndOwner = owner as HWND;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = path.as_mut_ptr();
        dialog.nMaxFile = path.len() as u32;
        dialog.lpstrTitle = title.as_ptr();
        dialog.lpstrDefExt = extension.as_ptr();
        dialog.Flags = OFN_EXPLORER | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT | OFN_HIDEREADONLY;
        if is_save {
            dialog.Flags |= OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST;
            GetSaveFileNameW(&mut dialog)
        } else {
            dialog.Flags |= OFN_FILEMUSTEXIST;
            GetOpenFileNameW(&mut dialog)
        }
    };
    let end = path.iter().position(|unit| *unit == 0)?;
    // A name that is not proper Unicode cannot be handed over.
    (chosen != 0)
        .then(|| String::from_utf16(&path[..end]).ok())
        .flatten()
}
