//! The main panel. It is created when called and destroyed when closed.
//!
//! Phase 1 holds only a message and a Close button. Search and the snippet
//! list replace them in phase 3.

use crate::app;
use crate::win::{APP_NAME, instance, load_icon, wide};
use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ClipboardShelf.Panel";
const ID_MESSAGE: i32 = 10;
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;

// Sizes at 100% scaling.
const WIDTH: i32 = 420;
const HEIGHT: i32 = 160;
const MARGIN: i32 = 16;
const BUTTON_WIDTH: i32 = 88;
const BUTTON_HEIGHT: i32 = 28;

thread_local! {
    static PANEL: Cell<HWND> = const { Cell::new(null_mut()) };
    static FONT: Cell<HFONT> = const { Cell::new(null_mut()) };
    /// The control to return the keyboard to when the panel is active again.
    static LAST_FOCUS: Cell<HWND> = const { Cell::new(null_mut()) };
}

/// The open panel, or null.
pub fn window() -> HWND {
    PANEL.get()
}

pub fn register() -> bool {
    let class_name = wide(CLASS);
    unsafe {
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(window_proc);
        class.hInstance = instance();
        class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        class.hbrBackground = (COLOR_WINDOW + 1) as HBRUSH;
        class.lpszClassName = class_name.as_ptr();
        RegisterClassW(&class) != 0
    }
}

/// Opens the panel, or brings the open one to the front.
///
/// An owned window gets no taskbar button, so tray mode passes the host.
pub fn open(owner: HWND) -> bool {
    unsafe {
        if PANEL.get().is_null() {
            let area = work_area_at_cursor();
            // Created hidden on the right monitor first, so its DPI is known.
            let panel = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                wide(CLASS).as_ptr(),
                wide(APP_NAME).as_ptr(),
                STYLE,
                area.left,
                area.top,
                0,
                0,
                owner,
                null_mut(),
                instance(),
                null(),
            );
            if panel.is_null() {
                return false;
            }
            let dpi = GetDpiForWindow(panel);
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: scale(WIDTH, dpi),
                bottom: scale(HEIGHT, dpi),
            };
            AdjustWindowRectExForDpi(&mut rect, STYLE, 0, WS_EX_CONTROLPARENT, dpi);
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            SetWindowPos(
                panel,
                null_mut(),
                area.left + (area.right - area.left - width) / 2,
                area.top + (area.bottom - area.top - height) / 2,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            apply_dpi(panel, dpi);
            LAST_FOCUS.set(GetDlgItem(panel, IDCANCEL));
        }
        let panel = PANEL.get();
        ShowWindow(panel, SW_SHOWNORMAL);
        SetForegroundWindow(panel);
        true
    }
}

pub fn close() {
    let panel = PANEL.get();
    if !panel.is_null() {
        unsafe { DestroyWindow(panel) };
    }
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

fn work_area_at_cursor() -> RECT {
    unsafe {
        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTOPRIMARY);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }
}

fn add_control(panel: HWND, class: &str, text: &str, style: u32, id: i32) {
    unsafe {
        CreateWindowExW(
            0,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            panel,
            id as usize as HMENU,
            instance(),
            null(),
        );
    }
}

/// Sets the font, icons and control positions for a display scale.
fn apply_dpi(panel: HWND, dpi: u32) {
    unsafe {
        let mut metrics: NONCLIENTMETRICSW = zeroed();
        metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS,
            metrics.cbSize,
            &mut metrics as *mut _ as *mut _,
            0,
            dpi,
        );
        let font = CreateFontIndirectW(&metrics.lfMessageFont);
        for id in [ID_MESSAGE, IDCANCEL] {
            SendMessageW(GetDlgItem(panel, id), WM_SETFONT, font as usize, 1);
        }
        let old = FONT.replace(font);
        if !old.is_null() {
            DeleteObject(old);
        }

        for (kind, width, height) in [
            (ICON_SMALL, SM_CXSMICON, SM_CYSMICON),
            (ICON_BIG, SM_CXICON, SM_CYICON),
        ] {
            let icon = load_icon(
                GetSystemMetricsForDpi(width, dpi),
                GetSystemMetricsForDpi(height, dpi),
            );
            SendMessageW(panel, WM_SETICON, kind as usize, icon as isize);
        }

        let mut client: RECT = zeroed();
        GetClientRect(panel, &mut client);
        let margin = scale(MARGIN, dpi);
        let (width, height) = (scale(BUTTON_WIDTH, dpi), scale(BUTTON_HEIGHT, dpi));
        let button_top = client.bottom - margin - height;
        MoveWindow(
            GetDlgItem(panel, ID_MESSAGE),
            margin,
            margin,
            client.right - 2 * margin,
            button_top - 2 * margin,
            1,
        );
        MoveWindow(
            GetDlgItem(panel, IDCANCEL),
            client.right - margin - width,
            button_top,
            width,
            height,
            1,
        );
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match message {
            WM_CREATE => {
                PANEL.set(window);
                add_control(
                    window,
                    "STATIC",
                    "The shelf is empty. Snippets arrive in the next version.",
                    0,
                    ID_MESSAGE,
                );
                add_control(
                    window,
                    "BUTTON",
                    "Close",
                    WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                    IDCANCEL,
                );
                0
            }
            // The Close button, and Esc through IsDialogMessage.
            WM_COMMAND if (wparam & 0xFFFF) as i32 == IDCANCEL => {
                close();
                0
            }
            // DefWindowProc would give the keyboard to the panel itself, which
            // ignores it, so remember and restore the focused control.
            WM_ACTIVATE => {
                if (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                    let focus = GetFocus();
                    if IsChild(window, focus) != 0 {
                        LAST_FOCUS.set(focus);
                    }
                } else {
                    SetFocus(LAST_FOCUS.get());
                }
                0
            }
            // Tells IsDialogMessage which button Enter presses.
            DM_GETDEFID => (DC_HASDEFID << 16 | IDCANCEL as u32) as LRESULT,
            WM_CTLCOLORSTATIC => GetSysColorBrush(COLOR_WINDOW) as LRESULT,
            WM_DPICHANGED => {
                let rect = &*(lparam as *const RECT);
                SetWindowPos(
                    window,
                    null_mut(),
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                apply_dpi(window, (wparam & 0xFFFF) as u32);
                0
            }
            WM_NCDESTROY => {
                PANEL.set(null_mut());
                LAST_FOCUS.set(null_mut());
                let font = FONT.replace(null_mut());
                if !font.is_null() {
                    DeleteObject(font);
                }
                app::panel_closed();
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}
