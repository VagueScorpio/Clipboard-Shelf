//! A small window that asks for passwords and waits for the answer.

use crate::app;
use crate::form::*;
use crate::win::{get_text, set_text, show_error, while_prompting};
use std::cell::Cell;
use std::mem::zeroed;
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Controls::EM_LIMITTEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use zeroize::Zeroizing;

pub const CLASS: &str = "ClipboardShelf.Prompt";
const NOTE: i32 = 80;
const OTHER: i32 = 81;
/// Labels, then boxes.
const LABELS: i32 = 82;
const BOXES: i32 = 86;
const NOTE_LINE: i32 = 17;
const ROW: i32 = 31;

pub struct Prompt<'a> {
    pub title: &'a str,
    pub note: &'a str,
    /// How many lines the note needs.
    pub note_lines: i32,
    /// The names of the boxes. At most four.
    pub fields: &'a [&'a str],
    /// Shows this in one box, to copy or write down, instead of asking.
    pub show: Option<&'a str>,
    pub ok: &'a str,
    /// The text of a third button.
    pub other: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Ok,
    Other,
    Cancel,
}

pub type Secrets = [Zeroizing<String>];

thread_local! {
    static FORM: Form = const { Form::new(CLASS, (400, 120), IDOK, layout) };
    static ANSWER: Cell<Option<Answer>> = const { Cell::new(None) };
    static NOTE_LINES: Cell<i32> = const { Cell::new(0) };
}

pub fn window() -> HWND {
    FORM.with(Form::window)
}

pub fn register() -> bool {
    FORM.with(|form| form.register(Some(window_proc)))
}

/// Shows the window until the user answers. After OK, `check` looks at what was
/// typed. If it returns a problem, the window says so and stays.
pub fn show(
    owner: HWND,
    prompt: &Prompt,
    mut check: impl FnMut(&Secrets) -> Result<(), String>,
) -> Answer {
    while_prompting(|| {
        let before = unsafe { GetForegroundWindow() };
        let window = open(owner, prompt);
        if window.is_null() {
            show_error(owner, "Windows could not open the password window.");
            return Answer::Cancel;
        }
        let count = prompt.fields.len();
        let answer = loop {
            let answer = wait(window);
            if answer != Answer::Ok || prompt.show.is_some() {
                break answer;
            }
            match check(&typed(window, count)) {
                Ok(()) => break answer,
                Err(problem) => {
                    show_error(window, &problem);
                    empty_boxes(window, count);
                    unsafe { SetFocus(GetDlgItem(window, BOXES)) };
                }
            }
        };
        if answer == Answer::Ok {
            wait_for_enter_key();
        }
        empty_boxes(window, count);
        close(window, owner, before);
        answer
    })
}

fn open(owner: HWND, prompt: &Prompt) -> HWND {
    let rows = prompt.fields.len() as i32;
    let height = 2 * MARGIN + GAP + prompt.note_lines * NOTE_LINE + rows * ROW + BUTTON_HEIGHT;
    NOTE_LINES.set(prompt.note_lines);
    ANSWER.set(None);
    let real_owner = if owner.is_null() {
        app::prompt_owner()
    } else {
        owner
    };
    FORM.with(|form| {
        // The whole recovery key must be visible, even with wide letters.
        let width = if prompt.show.is_some() { 560 } else { 400 };
        form.size.set((width, height));
        let window = form.create(prompt.title, real_owner, owner, BOXES);
        if window.is_null() {
            return window;
        }
        for (at, name) in (0..).zip(prompt.fields) {
            add_control(window, "STATIC", name, 0, 0, LABELS + at);
            let style = if prompt.show.is_some() {
                ES_READONLY
            } else {
                ES_PASSWORD
            };
            let style = WS_TABSTOP | WS_BORDER | (ES_AUTOHSCROLL | style) as u32;
            let edit = add_control(
                window,
                "EDIT",
                prompt.show.unwrap_or(""),
                style,
                0,
                BOXES + at,
            );
            unsafe { SendMessageW(edit, EM_LIMITTEXT, 1000, 0) };
        }
        let push = WS_TABSTOP | BS_PUSHBUTTON as u32;
        if let Some(text) = prompt.other {
            add_control(window, "BUTTON", text, push, 0, OTHER);
        }
        let default = WS_TABSTOP | BS_DEFPUSHBUTTON as u32;
        add_control(window, "BUTTON", prompt.ok, default, 0, IDOK);
        add_control(window, "BUTTON", "Cancel", push, 0, IDCANCEL);
        set_text(unsafe { GetDlgItem(window, NOTE) }, prompt.note);
        form.refresh(BOXES);
        if !owner.is_null() {
            unsafe { EnableWindow(owner, 0) };
        }
        form.show();
        window
    })
}

/// Runs the message loop until a button is pressed.
fn wait(window: HWND) -> Answer {
    unsafe {
        let mut message: MSG = zeroed();
        loop {
            if let Some(answer) = ANSWER.take() {
                return answer;
            }
            if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                // The app is ending, so let the main loop see it too.
                PostQuitMessage(0);
                return Answer::Cancel;
            }
            if IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

fn typed(window: HWND, count: usize) -> Vec<Zeroizing<String>> {
    (BOXES..)
        .take(count)
        .map(|id| get_text(unsafe { GetDlgItem(window, id) }))
        .collect()
}

fn empty_boxes(window: HWND, count: usize) {
    for id in (BOXES..).take(count) {
        set_text(unsafe { GetDlgItem(window, id) }, "");
    }
}

/// A held Enter key would go on in the window that comes next.
fn wait_for_enter_key() {
    let start = Instant::now();
    while unsafe { GetAsyncKeyState(VK_RETURN as i32) } < 0
        && start.elapsed() < Duration::from_secs(3)
    {
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn close(window: HWND, owner: HWND, before: HWND) {
    if !owner.is_null() {
        FORM.with(Form::close_over_owner);
        return;
    }
    unsafe {
        if GetForegroundWindow() == window {
            SetForegroundWindow(before);
        }
        DestroyWindow(window);
    }
}

fn layout(window: HWND, dpi: u32) {
    let px = |value| scale(value, dpi);
    let (width, height) = client_size(window);
    let (margin, gap) = (px(MARGIN), px(GAP));
    let wide = width - 2 * margin;
    let note = px(NOTE_LINES.get() * NOTE_LINE);
    place(window, NOTE, margin, margin, wide, note);
    let mut y = margin + note + gap;
    let label = px(112);
    for at in 0..4 {
        place(window, LABELS + at, margin, y + px(3), label, px(20));
        place(window, BOXES + at, margin + label, y, wide - label, px(23));
        y += px(ROW);
    }
    let (button_width, button_height) = (px(BUTTON_WIDTH), px(BUTTON_HEIGHT));
    let bottom = height - margin - button_height;
    place(window, OTHER, margin, bottom, px(130), button_height);
    let cancel = width - margin - button_width;
    place(
        window,
        IDCANCEL,
        cancel,
        bottom,
        button_width,
        button_height,
    );
    let ok = cancel - gap - button_width;
    place(window, IDOK, ok, bottom, button_width, button_height);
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
            add_control(window, "STATIC", "", 0x80, 0, NOTE);
            0
        }
        WM_COMMAND => {
            match (wparam & 0xFFFF) as i32 {
                IDOK => ANSWER.set(Some(Answer::Ok)),
                OTHER => ANSWER.set(Some(Answer::Other)),
                IDCANCEL => ANSWER.set(Some(Answer::Cancel)),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            ANSWER.set(Some(Answer::Cancel));
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
