//! The hidden host window, the app's running mode and the message loop.

use crate::args::Mode;
use crate::instance::ACKNOWLEDGED;
use crate::panel::Opened;
use crate::win::{instance, is_prompting, show_error, wide};
use crate::{editor, panel, paste, tray};
use std::cell::Cell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Shell::NIN_SELECT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HOST_CLASS: &str = "ClipboardShelf.Host";
/// Sent by a second launch. wparam is 1 when it was started with `--tray`.
pub const WM_SHOW_REQUEST: u32 = WM_APP + 2;
/// Sent by the tray icon when the user presses Enter or Space on it.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

thread_local! {
    static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
    static MODE: Cell<Mode> = const { Cell::new(Mode::AsNeeded) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Runs until the user exits. Returns false if Windows refused to start it.
pub fn run(mode: Mode) -> bool {
    MODE.set(mode);
    if !create_host() || !panel::register() || !editor::register() {
        return false;
    }
    match mode {
        Mode::Tray => tray::add(HOST.get()),
        Mode::AsNeeded => match open_panel() {
            Opened::Yes => {}
            Opened::Cancelled => return true,
            Opened::Failed => return false,
        },
    }
    message_loop();
    true
}

/// A real but never shown window. A message-only window would miss the
/// TaskbarCreated broadcast that follows an Explorer restart.
fn create_host() -> bool {
    let class_name = wide(HOST_CLASS);
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(host_proc);
        class.hInstance = instance();
        class.lpszClassName = class_name.as_ptr();
        if RegisterClassW(&class) == 0 {
            return false;
        }
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance(),
            null(),
        );
        HOST.set(host);
        !host.is_null()
    }
}

/// Sleeps inside GetMessageW until Windows has something to deliver.
fn message_loop() {
    unsafe {
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            // Gives the windows Tab, Enter and Esc handling.
            if panel::pretranslate(&message) {
                continue;
            }
            let forms = [editor::window(), panel::window()];
            if forms
                .into_iter()
                .any(|form| !form.is_null() && IsDialogMessageW(form, &message) != 0)
            {
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

pub fn host() -> HWND {
    HOST.get()
}

pub fn is_tray_mode() -> bool {
    MODE.get() == Mode::Tray
}

fn open_panel() -> Opened {
    let owner = match MODE.get() {
        Mode::Tray => HOST.get(),
        Mode::AsNeeded => null_mut(),
    };
    panel::open(owner)
}

fn open_panel_or_report() {
    // A question about the snippets is already on screen.
    if is_prompting() {
        return;
    }
    if matches!(open_panel(), Opened::Failed) {
        show_error(null_mut(), "Windows could not open the panel.");
    }
}

/// Called by the panel after its window is gone.
pub fn panel_closed() {
    if MODE.get() == Mode::AsNeeded {
        unsafe { PostQuitMessage(0) };
    }
}

fn exit() {
    if is_prompting() || !panel::try_close() {
        return;
    }
    if MODE.get() == Mode::Tray {
        tray::remove(HOST.get());
    }
    unsafe { PostQuitMessage(0) };
}

unsafe extern "system" fn host_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        tray::WM_TRAY => {
            match (lparam & 0xFFFF) as u32 {
                WM_LBUTTONDBLCLK | NIN_KEYSELECT => open_panel_or_report(),
                WM_CONTEXTMENU => {
                    let x = (wparam & 0xFFFF) as i16;
                    let y = (wparam >> 16 & 0xFFFF) as i16;
                    tray::show_menu(window, x.into(), y.into());
                }
                _ => {}
            }
            0
        }
        WM_SHOW_REQUEST => {
            if wparam == 1 && MODE.get() == Mode::AsNeeded {
                MODE.set(Mode::Tray);
                tray::add(window);
            }
            // Answer first, so a slow panel cannot make the sender time out.
            unsafe { ReplyMessage(ACKNOWLEDGED) };
            open_panel_or_report();
            ACKNOWLEDGED
        }
        WM_COMMAND => {
            match (wparam & 0xFFFF) as u32 {
                tray::CMD_OPEN => open_panel_or_report(),
                tray::CMD_EXIT => exit(),
                _ => {}
            }
            0
        }
        WM_TIMER if wparam == paste::TIMER => {
            paste::step();
            0
        }
        _ if message == TASKBAR_CREATED.get() && message != 0 => {
            if MODE.get() == Mode::Tray {
                tray::add(window);
            }
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
