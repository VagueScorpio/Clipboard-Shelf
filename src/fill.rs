//! Asks for the blanks of a snippet, one after the other, then pastes or
//! copies the finished text.
//!
//! Chosen in the panel, it opens over the panel. Started by a snippet's hotkey,
//! it stands alone and pastes into the window where the keys were pressed.

use crate::form::*;
use crate::win::{get_text, set_text, show_error, wide};
use crate::{app, blanks, panel, paste, tray};
use std::cell::RefCell;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_RETURN};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use zeroize::{Zeroize, Zeroizing};

const LABEL: i32 = 70;
const VALUE: i32 = 71;
const BACK: i32 = 72;
/// Shows "&" as it is and ends a long line with dots.
const SS_NAME: u32 = 0x80 | 0x4000;

/// What to do with the finished text.
#[derive(Clone, Copy)]
pub struct Purpose {
    pub will_paste: bool,
    /// Put the earlier clipboard text back after the paste.
    pub keep_earlier: bool,
    /// Keep it out of clipboard history.
    pub private: bool,
    /// The window to paste into. None: the panel is open and knows it.
    pub target: Option<HWND>,
}

struct Filling {
    text: Zeroizing<String>,
    names: Vec<String>,
    values: Vec<String>,
    /// The blank that is on screen.
    at: usize,
    purpose: Purpose,
}

impl Drop for Filling {
    fn drop(&mut self) {
        self.values.zeroize();
    }
}

thread_local! {
    static FORM: Form = const { Form::new("ClipboardShelf.Fill", (380, 116), IDOK, layout) };
    static FILLING: RefCell<Option<Filling>> = const { RefCell::new(None) };
}

pub fn window() -> HWND {
    FORM.with(Form::window)
}

pub fn register() -> bool {
    FORM.with(|form| form.register(Some(window_proc)))
}

/// True if a snippet is already being filled in. Its window comes to the front.
pub fn bring_to_front() -> bool {
    let window = window();
    !window.is_null() && {
        unsafe { SetForegroundWindow(window) };
        true
    }
}

/// Opens the window. `text` must have at least one blank.
pub fn open(title: &str, text: Zeroizing<String>, purpose: Purpose) {
    let owner = match purpose.target {
        Some(_) => app::host(),
        None => panel::window(),
    };
    let over = if purpose.target.is_none() {
        owner
    } else {
        null_mut()
    };
    let title = Zeroizing::new(format!("Fill in: {title}"));
    let window = FORM.with(|form| form.create(&title, owner, over, VALUE));
    if window.is_null() {
        show_error(over, "Windows could not open the window for the blanks.");
        return;
    }
    let names: Vec<String> = blanks::names(&text).into_iter().map(Into::into).collect();
    let values = names
        .iter()
        .map(|name| {
            if name.eq_ignore_ascii_case("date") {
                today()
            } else {
                String::new()
            }
        })
        .collect();
    FILLING.set(Some(Filling {
        text,
        names,
        values,
        at: 0,
        purpose,
    }));
    if !over.is_null() {
        unsafe { EnableWindow(over, 0) };
    }
    show_blank(window);
    FORM.with(Form::show);
}

/// Closes the window if it stands alone. False: there is none.
pub fn close_alone() -> bool {
    let window = window();
    let is_alone = FILLING.with_borrow(|filling| {
        filling
            .as_ref()
            .is_some_and(|filling| filling.purpose.target.is_some())
    });
    if is_alone {
        unsafe { DestroyWindow(window) };
    }
    is_alone
}

/// A held Enter key would run through the blanks. True: the message is used up.
pub fn pretranslate(message: &MSG) -> bool {
    let is_repeat = message.lParam & 1 << 30 != 0;
    let window = window();
    message.message == WM_KEYDOWN
        && message.wParam as u16 == VK_RETURN
        && is_repeat
        && !window.is_null()
        && unsafe { IsChild(window, message.hwnd) } != 0
}

/// Today in the short form that the user chose in Windows.
fn today() -> String {
    let mut buffer = [0u16; 80];
    let length = unsafe {
        GetDateFormatEx(
            null_mut(),
            DATE_SHORTDATE,
            null_mut(),
            null_mut(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
            null_mut(),
        )
    };
    // The length counts the closing zero.
    String::from_utf16_lossy(&buffer[..(length.max(1) - 1) as usize])
}

fn show_blank(window: HWND) {
    let Some((label, value, is_first, is_last, will_paste)) = FILLING.with_borrow(|filling| {
        let filling = filling.as_ref()?;
        let (at, count) = (filling.at, filling.names.len());
        let name = &filling.names[at];
        let label = if count == 1 {
            name.clone()
        } else {
            format!("{name} ({} of {count})", at + 1)
        };
        let value = Zeroizing::new(filling.values[at].clone());
        let is_last = at + 1 == count;
        Some((label, value, at == 0, is_last, filling.purpose.will_paste))
    }) else {
        return;
    };
    let next = match (is_last, will_paste) {
        (false, _) => "&Next",
        (true, true) => "&Paste",
        (true, false) => "&Copy",
    };
    unsafe {
        let box_ = GetDlgItem(window, VALUE);
        set_text(GetDlgItem(window, LABEL), &label);
        set_text(box_, &value);
        set_text(GetDlgItem(window, IDOK), next);
        // First, so that a disabled Back button cannot keep the keyboard.
        SetFocus(box_);
        SendMessageW(box_, EM_SETSEL, 0, -1);
        EnableWindow(GetDlgItem(window, BACK), !is_first as i32);
    }
}

/// Keeps what is typed and moves on. Steps past the last blank finish.
fn go(window: HWND, step: isize) {
    if paste::is_busy() {
        return;
    }
    let mut typed = get_text(unsafe { GetDlgItem(window, VALUE) });
    let finished = FILLING.with_borrow_mut(|filling| {
        let filling = filling.as_mut()?;
        std::mem::swap(&mut filling.values[filling.at], &mut *typed);
        let next = filling.at.saturating_add_signed(step);
        if next < filling.names.len() {
            filling.at = next;
            return None;
        }
        let text = Zeroizing::new(blanks::fill(&filling.text, &filling.values));
        Some((text, filling.purpose))
    });
    match finished {
        Some((text, purpose)) => finish(window, &text, purpose),
        None => show_blank(window),
    }
}

fn finish(window: HWND, text: &str, purpose: Purpose) {
    // On failure the window stays open, so no typing is lost.
    if let Err(error) = paste::copy(app::host(), text, purpose.keep_earlier, purpose.private) {
        panel::report_copy_error(window, &error);
        return;
    }
    match purpose.target {
        None => {
            FORM.with(Form::close_over_owner);
            panel::finish(purpose.will_paste);
        }
        // The paste closes this window once the keys are released.
        Some(target) if purpose.will_paste => paste::begin_into(target),
        Some(_) => {
            cancel(window);
            tray::notify(app::host(), paste::COPIED);
        }
    }
}

/// Closes the window and returns to where the user was.
fn cancel(window: HWND) {
    if paste::is_busy() {
        return;
    }
    let target = FILLING.with_borrow(|filling| filling.as_ref()?.purpose.target);
    match target {
        None => FORM.with(Form::close_over_owner),
        Some(target) => unsafe {
            if GetForegroundWindow() == window {
                SetForegroundWindow(target);
            }
            DestroyWindow(window);
        },
    }
}

fn add_controls(window: HWND) {
    add_control(window, "STATIC", "", SS_NAME, 0, LABEL);
    let edit = WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32;
    let value = add_control(window, "EDIT", "", edit, 0, VALUE);
    let push = WS_TABSTOP | BS_PUSHBUTTON as u32;
    add_control(window, "BUTTON", "&Back", push, 0, BACK);
    let default = WS_TABSTOP | BS_DEFPUSHBUTTON as u32;
    add_control(window, "BUTTON", "", default, 0, IDOK);
    add_control(window, "BUTTON", "Cancel", push, 0, IDCANCEL);
    unsafe {
        let hint = wide("Leave empty to paste nothing here");
        SendMessageW(value, EM_SETCUEBANNER, 1, hint.as_ptr() as LPARAM);
        SendMessageW(value, EM_LIMITTEXT, 0, 0);
    }
}

fn layout(window: HWND, dpi: u32) {
    let px = |value| scale(value, dpi);
    let (width, height) = client_size(window);
    let (margin, gap) = (px(MARGIN), px(GAP));
    let wide = width - 2 * margin;
    place(window, LABEL, margin, margin, wide, px(18));
    place(window, VALUE, margin, margin + px(22), wide, px(23));
    let (button_width, button_height) = (px(BUTTON_WIDTH), px(BUTTON_HEIGHT));
    let bottom = height - margin - button_height;
    let mut x = width - margin - button_width;
    for id in [IDCANCEL, IDOK, BACK] {
        place(window, id, x, bottom, button_width, button_height);
        x -= button_width + gap;
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(result) = FORM.with(|form| form.handle(window, message, wparam, lparam)) {
        return result;
    }
    match message {
        WM_CREATE => {
            add_controls(window);
            0
        }
        WM_COMMAND => {
            match (wparam & 0xFFFF) as i32 {
                IDOK => go(window, 1),
                BACK => go(window, -1),
                IDCANCEL => cancel(window),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            cancel(window);
            0
        }
        WM_NCDESTROY => {
            FILLING.set(None);
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
