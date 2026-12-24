//! The icon by the clock and its right-click menu.

use crate::win::{APP_NAME, load_icon, wide};
use std::mem::{size_of, zeroed};
use std::ptr::null;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Sent by Windows to the host window when the icon is used.
pub const WM_TRAY: u32 = WM_APP + 1;

pub const CMD_OPEN: u32 = 100;
pub const CMD_ADD_CLIPBOARD: u32 = 101;
pub const CMD_SETTINGS: u32 = 102;
pub const CMD_PAUSE_HOTKEYS: u32 = 103;
pub const CMD_EXIT: u32 = 104;
pub const CMD_LOCK: u32 = 105;
pub const CMD_IMPORT: u32 = 106;
pub const CMD_EXPORT: u32 = 107;

fn icon_data(host: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = host;
    data.uID = 1;
    data
}

pub fn add(host: HWND) {
    unsafe {
        let dpi = GetDpiForWindow(host);
        let mut data = icon_data(host);
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = load_icon(
            GetSystemMetricsForDpi(SM_CXSMICON, dpi),
            GetSystemMetricsForDpi(SM_CYSMICON, dpi),
        );
        let tip = wide(APP_NAME);
        data.szTip[..tip.len()].copy_from_slice(&tip);
        // If Explorer is not ready yet, it sends TaskbarCreated later and the
        // host window calls this again.
        if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
        }
    }
}

pub fn remove(host: HWND) {
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &icon_data(host));
    }
}

/// Shows the menu at a screen position. The choice arrives as WM_COMMAND.
pub fn show_menu(host: HWND, x: i32, y: i32, hotkeys_paused: bool, can_lock: bool) {
    let items = [
        (CMD_OPEN, "&Open"),
        (CMD_ADD_CLIPBOARD, "&Add from clipboard"),
        (CMD_SETTINGS, "&Settings"),
        (CMD_IMPORT, "&Import..."),
        (CMD_EXPORT, "Expo&rt..."),
        (CMD_PAUSE_HOTKEYS, "&Pause hotkeys"),
        (CMD_LOCK, "&Lock"),
        (CMD_EXIT, "E&xit"),
    ];
    unsafe {
        let menu = CreatePopupMenu();
        for (id, label) in items {
            // Only while encryption is on and the password was given.
            if id == CMD_LOCK && !can_lock {
                continue;
            }
            if id == CMD_EXIT {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
            AppendMenuW(menu, MF_STRING, id as usize, wide(label).as_ptr());
        }
        if hotkeys_paused {
            CheckMenuItem(menu, CMD_PAUSE_HOTKEYS, MF_CHECKED);
        }
        SetMenuDefaultItem(menu, CMD_OPEN, 0);
        // Without this, the menu stays open when the user clicks elsewhere.
        SetForegroundWindow(host);
        TrackPopupMenuEx(menu, TPM_RIGHTBUTTON, x, y, host, null());
        // Lets the next click on the icon open the menu again.
        PostMessageW(host, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}

/// Shows a brief notification from the tray icon.
pub fn notify(host: HWND, text: &str) {
    let mut data = icon_data(host);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME;
    copy(&mut data.szInfoTitle, APP_NAME);
    copy(&mut data.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

/// Copies text into a fixed buffer, cut to leave room for the closing zero.
fn copy(buffer: &mut [u16], text: &str) {
    let room = buffer.len() - 1;
    for (slot, unit) in buffer[..room].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
}
