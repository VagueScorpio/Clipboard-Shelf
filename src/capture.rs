//! Add from clipboard: saves the text that is on the clipboard right now.

use crate::clipboard::{self, Captured};
use crate::win::{ask, is_prompting};
use crate::{app, panel, tray};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK};

/// Called by the hotkey and the tray menu. The answer is a notification.
pub fn from_anywhere() {
    let message = if is_prompting() {
        "Nothing was added. Clipboard Shelf is waiting for an answer in another window.".to_owned()
    } else {
        match add() {
            Some(Answer::Added(message) | Answer::NotAdded(message)) => message,
            None => return,
        }
    };
    tray::notify(app::host(), &message);
}

/// Called by the button. Without the tray icon there are no notifications, but
/// the panel shows and selects the new snippet.
pub fn from_panel(panel: HWND) {
    match add() {
        Some(Answer::Added(message)) if app::is_tray_mode() => {
            tray::notify(app::host(), &message);
        }
        Some(Answer::NotAdded(message)) => {
            ask(panel, &message, MB_OK | MB_ICONINFORMATION);
        }
        _ => {}
    }
}

pub enum Answer {
    Added(String),
    NotAdded(String),
}

/// None: the user already knows why it failed.
fn add() -> Option<Answer> {
    let problem = match clipboard::capture(app::host()) {
        Captured::Text(text) if !text.trim().is_empty() => return panel::store_captured(text),
        Captured::Text(_) | Captured::NoText => {
            "Nothing was added. There is no text on the clipboard."
        }
        Captured::Private => {
            "Nothing was added. The program you copied from marked this text as private, \
             as password managers do."
        }
        Captured::Busy => "Nothing was added. Another program is using the clipboard. Try again.",
    };
    Some(Answer::NotAdded(problem.to_owned()))
}
