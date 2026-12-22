//! Keeps one copy of the app running per signed-in user session.

use crate::app::{HOST_CLASS, WM_SHOW_REQUEST};
use crate::args::Mode;
use crate::win::wide;
use std::ptr::null;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// The running copy returns this to prove that it handled the request.
pub const ACKNOWLEDGED: LRESULT = 0x5348;

pub enum Claim {
    /// This is the only copy.
    First,
    /// A running copy took the request.
    HandedOver,
    /// Another copy exists but did not answer.
    NoAnswer,
}

/// Becomes the running copy, or asks the existing one to open its panel.
///
/// Retries briefly because the other copy may still be starting or closing.
pub fn claim(mode: Mode) -> Claim {
    let name = wide("Local\\ClipboardShelf.SingleInstance");
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        unsafe {
            let mutex = CreateMutexW(null(), 0, name.as_ptr());
            if !mutex.is_null() {
                if GetLastError() != ERROR_ALREADY_EXISTS {
                    // Left open on purpose: Windows releases it at exit.
                    return Claim::First;
                }
                CloseHandle(mutex);
            }
        }
        if hand_over(mode) {
            return Claim::HandedOver;
        }
        if Instant::now() >= deadline {
            return Claim::NoAnswer;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn hand_over(mode: Mode) -> bool {
    unsafe {
        let host = FindWindowW(wide(HOST_CLASS).as_ptr(), null());
        if host.is_null() {
            return false;
        }
        // Let the running copy bring its panel to the front.
        let mut process = 0;
        GetWindowThreadProcessId(host, &mut process);
        AllowSetForegroundWindow(process);

        let mut answer = 0;
        SendMessageTimeoutW(
            host,
            WM_SHOW_REQUEST,
            (mode == Mode::Tray) as usize,
            0,
            SMTO_ABORTIFHUNG,
            1000,
            &mut answer,
        );
        answer as LRESULT == ACKNOWLEDGED
    }
}
