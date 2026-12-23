//! Small helpers over the raw Win32 calls.

use crate::lock;
use std::cell::Cell;
use std::ptr::null;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use zeroize::Zeroizing;

pub const APP_NAME: &str = "Clipboard Shelf";
/// Resource number of the icon in `assets/app.rc`.
pub const ICON_ID: usize = 1;

thread_local! {
    static PROMPTING: Cell<bool> = const { Cell::new(false) };
}

/// UTF-16 text with the closing zero that Win32 expects. Wiped when dropped,
/// because it can come from an encrypted snippet.
pub fn wide(text: &str) -> Zeroizing<Vec<u16>> {
    // Room for all of it, because growing would leave copies behind.
    let mut units = Vec::with_capacity(text.len() + 1);
    units.extend(text.encode_utf16().chain([0]));
    Zeroizing::new(units)
}

/// Text from UTF-16, made in one piece so that no copies are left behind.
pub fn from_wide(units: &[u16]) -> String {
    let mut text = String::with_capacity(units.len() * 3);
    let characters = char::decode_utf16(units.iter().copied());
    text.extend(characters.map(|character| character.unwrap_or(char::REPLACEMENT_CHARACTER)));
    text
}

/// Lower case for comparing. Wiped when dropped.
pub fn lower(text: &str) -> Zeroizing<String> {
    // Lower case is hardly ever longer. The room covers those cases too.
    let mut lower = String::with_capacity(text.len() * 3);
    lower.extend(text.chars().flat_map(char::to_lowercase));
    Zeroizing::new(lower)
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
    if !before {
        lock::prompting_ended();
    }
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

pub fn get_text(window: HWND) -> Zeroizing<String> {
    unsafe {
        let mut buffer = Zeroizing::new(vec![0u16; GetWindowTextLengthW(window) as usize + 1]);
        let length = GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32);
        Zeroizing::new(from_wide(&buffer[..length as usize]))
    }
}
