//! Small helpers over the raw Win32 calls.

use std::ptr::null;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const APP_NAME: &str = "Clipboard Shelf";
/// Resource number of the icon in `assets/app.rc`.
pub const ICON_ID: usize = 1;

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

pub fn show_error(owner: HWND, text: &str) {
    unsafe {
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide(APP_NAME).as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
