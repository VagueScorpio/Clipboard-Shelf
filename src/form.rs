//! What the windows share: scaling, fonts, icons and keyboard
//! focus for a plain window that behaves like a dialog.

use crate::win::{instance, load_icon, wide};
use std::cell::Cell;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, SetActiveWindow, SetFocus,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN;
const EX_STYLE: u32 = WS_EX_CONTROLPARENT;

pub const MARGIN: i32 = 12;
pub const GAP: i32 = 8;
pub const BUTTON_WIDTH: i32 = 84;
pub const BUTTON_HEIGHT: i32 = 28;

pub struct Form {
    pub class: &'static str,
    /// Smallest and first client size at 100% scaling.
    pub size: Cell<(i32, i32)>,
    /// The button that Enter presses.
    pub default_button: i32,
    /// Places the controls. Called when the size or scale changes.
    pub layout: fn(HWND, u32),
    style: u32,
    window: Cell<HWND>,
    font: Cell<HFONT>,
    /// The control to return the keyboard to when the window is active again.
    last_focus: Cell<HWND>,
}

impl Form {
    pub const fn new(
        class: &'static str,
        size: (i32, i32),
        default_button: i32,
        layout: fn(HWND, u32),
    ) -> Form {
        Form {
            class,
            size: Cell::new(size),
            default_button,
            layout,
            style: STYLE,
            window: Cell::new(null_mut()),
            font: Cell::new(null_mut()),
            last_focus: Cell::new(null_mut()),
        }
    }

    /// Adds the button that minimizes the window to the taskbar.
    pub const fn with_minimize(mut self) -> Form {
        self.style |= WS_MINIMIZEBOX;
        self
    }

    /// The open window, or null.
    pub fn window(&self) -> HWND {
        self.window.get()
    }

    pub fn register(&self, procedure: WNDPROC) -> bool {
        let class_name = wide(self.class);
        unsafe {
            let mut class: WNDCLASSW = zeroed();
            class.lpfnWndProc = procedure;
            class.hInstance = instance();
            class.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            class.hbrBackground = (COLOR_WINDOW + 1) as HBRUSH;
            class.lpszClassName = class_name.as_ptr();
            RegisterClassW(&class) != 0
        }
    }

    /// Creates the window hidden, centered over `over` or on the screen that
    /// has the mouse. Its controls are made in WM_CREATE.
    pub fn create(&self, title: &str, owner: HWND, over: HWND, focus: i32) -> HWND {
        unsafe {
            let mut center = POINT { x: 0, y: 0 };
            if over.is_null() {
                GetCursorPos(&mut center);
            } else {
                let mut rect: RECT = zeroed();
                GetWindowRect(over, &mut rect);
                center.x = (rect.left + rect.right) / 2;
                center.y = (rect.top + rect.bottom) / 2;
            }
            let area = work_area(center);
            if over.is_null() {
                center.x = (area.left + area.right) / 2;
                center.y = (area.top + area.bottom) / 2;
            }
            // Created on the right monitor first, so its scale is known.
            let window = CreateWindowExW(
                EX_STYLE,
                wide(self.class).as_ptr(),
                wide(title).as_ptr(),
                self.style,
                area.left,
                area.top,
                0,
                0,
                owner,
                null_mut(),
                instance(),
                null(),
            );
            if window.is_null() {
                return window;
            }
            let dpi = dpi_of(window);
            let (width, height) = self.frame_size(dpi);
            let width = width.min(area.right - area.left);
            let height = height.min(area.bottom - area.top);
            self.apply_scale(window, dpi);
            SetWindowPos(
                window,
                null_mut(),
                (center.x - width / 2).clamp(area.left, area.right - width),
                (center.y - height / 2).clamp(area.top, area.bottom - height),
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            self.last_focus.set(GetDlgItem(window, focus));
            window
        }
    }

    /// Sets up controls that were added after `create`.
    pub fn refresh(&self, focus: i32) {
        let window = self.window.get();
        let dpi = dpi_of(window);
        self.apply_scale(window, dpi);
        (self.layout)(window, dpi);
        self.last_focus.set(unsafe { GetDlgItem(window, focus) });
    }

    pub fn show(&self) {
        unsafe {
            ShowWindow(self.window.get(), SW_SHOWNORMAL);
            SetForegroundWindow(self.window.get());
        }
    }

    /// Brings the open window back from the taskbar if it is minimized.
    pub fn restore(&self) {
        unsafe {
            if IsIconic(self.window.get()) != 0 {
                ShowWindow(self.window.get(), SW_RESTORE);
            }
        }
    }

    /// Closes a window that disabled its owner while it was open.
    pub fn close_over_owner(&self) {
        let window = self.window.get();
        unsafe {
            let owner = GetWindow(window, GW_OWNER);
            EnableWindow(owner, 1);
            // Windows usually activates the owner by itself, but after a message
            // box it can pick another program instead. Skipped if the
            // user is working in another program now.
            if GetForegroundWindow() == window {
                SetActiveWindow(owner);
            }
            DestroyWindow(window);
        }
    }

    /// Handles the messages all windows treat alike.
    pub fn handle(
        &self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        unsafe {
            match message {
                WM_NCCREATE => {
                    self.window.set(window);
                    None
                }
                // DefWindowProc would give the keyboard to the window itself,
                // which ignores it, so remember and restore the control.
                WM_ACTIVATE => {
                    if (wparam & 0xFFFF) as u32 == WA_INACTIVE {
                        let focus = GetFocus();
                        if IsChild(window, focus) != 0 {
                            self.last_focus.set(focus);
                        }
                    } else {
                        SetFocus(self.last_focus.get());
                    }
                    Some(0)
                }
                // Tells IsDialogMessage which button Enter presses.
                DM_GETDEFID => Some((DC_HASDEFID << 16 | self.default_button as u32) as LRESULT),
                WM_CTLCOLORSTATIC => Some(GetSysColorBrush(COLOR_WINDOW) as LRESULT),
                WM_SIZE => {
                    // Minimized, it has no room to place anything in.
                    if wparam as u32 != SIZE_MINIMIZED {
                        (self.layout)(window, dpi_of(window));
                    }
                    Some(0)
                }
                WM_GETMINMAXINFO => {
                    let (width, height) = self.frame_size(dpi_of(window));
                    let info = &mut *(lparam as *mut MINMAXINFO);
                    info.ptMinTrackSize = POINT {
                        x: width,
                        y: height,
                    };
                    Some(0)
                }
                WM_DPICHANGED => {
                    self.apply_scale(window, (wparam & 0xFFFF) as u32);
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
                    (self.layout)(window, (wparam & 0xFFFF) as u32);
                    Some(0)
                }
                WM_NCDESTROY => {
                    self.window.set(null_mut());
                    self.last_focus.set(null_mut());
                    let font = self.font.replace(null_mut());
                    if !font.is_null() {
                        DeleteObject(font);
                    }
                    None
                }
                _ => None,
            }
        }
    }

    fn frame_size(&self, dpi: u32) -> (i32, i32) {
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: scale(self.size.get().0, dpi),
            bottom: scale(self.size.get().1, dpi),
        };
        unsafe { AdjustWindowRectExForDpi(&mut rect, self.style, 0, EX_STYLE, dpi) };
        (rect.right - rect.left, rect.bottom - rect.top)
    }

    /// Sets the font and icons for a display scale.
    fn apply_scale(&self, window: HWND, dpi: u32) {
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
            EnumChildWindows(window, Some(set_font), font as LPARAM);
            let old = self.font.replace(font);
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
                SendMessageW(window, WM_SETICON, kind as usize, icon as isize);
            }
        }
    }
}

unsafe extern "system" fn set_font(control: HWND, font: LPARAM) -> i32 {
    unsafe { SendMessageW(control, WM_SETFONT, font as usize, 1) };
    1
}

/// The display scale of a window. 96 is 100%.
pub fn dpi_of(window: HWND) -> u32 {
    // Lets a debug build show how the windows look on another display.
    #[cfg(debug_assertions)]
    if let Some(dpi) = std::env::var("SHELF_DPI")
        .ok()
        .and_then(|dpi| dpi.parse().ok())
    {
        return dpi;
    }
    unsafe { GetDpiForWindow(window) }
}

pub fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

fn work_area(point: POINT) -> RECT {
    unsafe {
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        info.rcWork
    }
}

pub fn client_size(window: HWND) -> (i32, i32) {
    unsafe {
        let mut rect: RECT = zeroed();
        GetClientRect(window, &mut rect);
        (rect.right, rect.bottom)
    }
}

pub fn add_control(
    window: HWND,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    id: i32,
) -> HWND {
    unsafe {
        CreateWindowExW(
            ex_style,
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            0,
            0,
            window,
            id as usize as HMENU,
            instance(),
            null(),
        )
    }
}

pub fn place(window: HWND, id: i32, x: i32, y: i32, width: i32, height: i32) {
    unsafe { MoveWindow(GetDlgItem(window, id), x, y, width.max(0), height.max(0), 1) };
}
