//! Small helpers over the raw Win32 calls.

use std::cell::Cell;
use std::ptr::null;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const APP_NAME: &str = "Clipboard Shelf";
/// Resource number of the icon in `assets/app.rc`.
pub const ICON_ID: usize = 1;

thread_local! {
    static PROMPTING: Cell<bool> = const { Cell::new(false) };
}

/// UTF-16 text with the closing zero that Win32 expects.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn instance() -> HINSTANCE {
    unsafe { GetModuleHandleW(null()) }
}

/// Loads the app icon. The handle is shared, so it must not be destroyed.
pub fn load_icon(width: i32, height: i32) -> HICON {
    unsafe {
        LoadImageW(
            instance(),
            ICON_ID as *const u16,
            IMAGE_ICON,
            width,
            height,
            LR_SHARED,
        )
    }
}

/// True while a message box or folder picker waits for an answer. The tray
/// icon still works then, so its commands check this first.
pub fn is_prompting() -> bool {
    PROMPTING.get()
}

/// Runs a blocking dialog with `is_prompting` set.
pub fn while_prompting<T>(dialog: impl FnOnce() -> T) -> T {
    let before = PROMPTING.replace(true);
    let answer = dialog();
    PROMPTING.set(before);
    answer
}

/// Shows a message box and returns the button that was pressed.
pub fn ask(owner: HWND, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    while_prompting(|| unsafe {
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide(APP_NAME).as_ptr(),
            style | MB_SETFOREGROUND,
        )
    })
}

pub fn show_error(owner: HWND, text: &str) {
    ask(owner, text, MB_OK | MB_ICONERROR);
}

pub fn set_text(window: HWND, text: &str) {
    unsafe { SetWindowTextW(window, wide(text).as_ptr()) };
}

pub fn get_text(window: HWND) -> String {
    unsafe {
        let mut buffer = vec![0u16; GetWindowTextLengthW(window) as usize + 1];
        let length = GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32);
        String::from_utf16_lossy(&buffer[..length as usize])
    }
}
