//! A box that shows a key combination. The user clicks it and presses the keys.

use crate::combo::{self, Combo};
use crate::form::add_control;
use crate::hotkeys;
use crate::settings::Keys;
use crate::win::{set_text, show_error};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Marks a key box in the window's user data. The combination sits below it.
const MARK: isize = 0x4B00_0000;

pub fn add(window: HWND, id: i32) {
    let style = WS_TABSTOP | WS_BORDER | (ES_READONLY | ES_CENTER | ES_AUTOHSCROLL) as u32;
    add_control(window, "EDIT", "", style, 0, id);
    set(window, id, None);
}

pub fn set(window: HWND, id: i32, keys: Keys) {
    let packed = keys.map_or(0, |combo| {
        (combo.modifiers as isize) << 16 | combo.key as isize
    });
    let text = match keys {
        None => "None".to_owned(),
        Some(combo) if hotkeys::is_taken(combo) => format!("{combo} (taken)"),
        Some(combo) => combo.to_string(),
    };
    unsafe {
        let control = GetDlgItem(window, id);
        SetWindowLongPtrW(control, GWLP_USERDATA, MARK | packed);
        set_text(control, &text);
    }
}

pub fn get(window: HWND, id: i32) -> Keys {
    let packed = unsafe { GetWindowLongPtrW(GetDlgItem(window, id), GWLP_USERDATA) };
    let combo = Combo::new((packed >> 16 & 0xFF) as u8, packed as u16);
    (combo.key != 0).then_some(combo)
}

/// Call for EN_SETFOCUS and EN_KILLFOCUS of a key box.
pub fn focus_changed(event: u32) {
    match event {
        EN_SETFOCUS => hotkeys::suspend(true),
        EN_KILLFOCUS => hotkeys::suspend(false),
        _ => {}
    }
}

/// Fills the key box that has the keyboard. True: the message is used up.
///
/// `used_by` names what already uses a combination inside the app.
pub fn pretranslate(message: &MSG, used_by: impl Fn(i32, Combo) -> Option<String>) -> bool {
    let control = message.hwnd;
    unsafe {
        if control.is_null() || GetWindowLongPtrW(control, GWLP_USERDATA) & 0xFF00_0000 != MARK {
            return false;
        }
        match message.message {
            WM_KEYDOWN | WM_SYSKEYDOWN => {}
            // Left alone, a released Alt key would open the window menu.
            WM_SYSKEYUP | WM_SYSCHAR => return true,
            _ => return false,
        }
        let combo = combo::pressed(message.wParam as u16);
        if combo::is_ignored(combo.key) {
            return true;
        }
        if combo == Combo::new(combo::ALT, VK_F4) {
            return false;
        }
        let window = GetParent(control);
        let id = GetDlgCtrlID(control);
        if combo.modifiers & !combo::SHIFT == 0 {
            match combo.key {
                // These still move around and close the window.
                VK_TAB | VK_RETURN | VK_ESCAPE => return false,
                VK_BACK | VK_DELETE => {
                    set(window, id, None);
                    return true;
                }
                _ => {}
            }
        }
        let problem = combo
            .problem()
            .or_else(|| {
                used_by(id, combo).map(|name| format!("{combo} is already used for {name}."))
            })
            .or_else(|| {
                (!hotkeys::is_available(combo))
                    .then(|| format!("{combo} is taken by another program or by Windows."))
            });
        match problem {
            None => set(window, id, Some(combo)),
            Some(problem) => show_error(window, &format!("{problem}\n\nThe old keys were kept.")),
        }
    }
    true
}
