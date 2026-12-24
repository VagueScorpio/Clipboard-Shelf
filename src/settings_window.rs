//! The Settings window. Nothing changes until Save.

use crate::combo::Combo;
use crate::form::*;
use crate::settings::{ActionKeys, MOST_LOCK_MINUTES, Settings};
use crate::win::{get_text, set_text, show_error};
use crate::{app, encryption, hotkeys, keybox, panel, startup, transfer};
use std::path::Path;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TRAY: i32 = 30;
const STARTUP: i32 = 31;
const CHOOSE_LABEL: i32 = 32;
const PASTE: i32 = 33;
const COPY: i32 = 34;
const RESTORE: i32 = 35;
const KEYS_HINT: i32 = 36;
const NOTE: i32 = 37;
const DEFAULTS: i32 = 38;
const ENCRYPTION: i32 = 90;
const ENCRYPT: i32 = 91;
const PASSWORD: i32 = 92;
const LOCK_LABEL: i32 = 93;
const LOCK_MINUTES: i32 = 94;
const LOCK_UNIT: i32 = 95;
const IMPORT: i32 = 96;
const EXPORT: i32 = 97;
/// Seven labels, then seven key boxes, in the order of `ActionKeys::list`.
const KEY_LABELS: i32 = 40;
const KEY_BOXES: i32 = 50;
const LAST_KEY_BOX: i32 = 56;

/// Breaks long paths at any character and shows "&" as it is.
const SS_NOTE: u32 = 0x2000 | 0x80;

const HINT: &str = "Keys: click a box and press the keys. Backspace clears it. \
    If nothing appears, or it says taken, another program uses those keys. \
    The first three work in every program while the app is in the tray. \
    The others work in the panel.";

thread_local! {
    static FORM: Form =
        const { Form::new("ClipboardShelf.Settings", (520, 566), IDOK, layout) };
}

pub fn window() -> HWND {
    FORM.with(Form::window)
}

pub fn register() -> bool {
    FORM.with(|form| form.register(Some(window_proc)))
}

pub fn open(owner: HWND, settings: &Settings, is_encrypted: bool, file: &Path) {
    let window = FORM.with(|form| form.create("Settings", owner, owner, TRAY));
    if window.is_null() {
        show_error(owner, "Windows could not open Settings.");
        return;
    }
    show_settings(window, settings);
    let file = format!(
        "The snippets and settings are saved in:\r\n{}",
        file.display()
    );
    set_text(unsafe { GetDlgItem(window, NOTE) }, &file);
    show_encryption(window, is_encrypted);
    unsafe { EnableWindow(owner, 0) };
    FORM.with(Form::show);
}

fn show_settings(window: HWND, settings: &Settings) {
    // Shows what the app does now, which --tray can set without the option.
    check(window, TRAY, app::is_tray_mode());
    check(window, STARTUP, startup::is_on());
    check(window, PASTE, !settings.copy_only);
    check(window, COPY, settings.copy_only);
    check(window, RESTORE, settings.restore_clipboard);
    for (id, (_, keys)) in (KEY_BOXES..).zip(settings.keys.list()) {
        keybox::set(window, id, keys);
    }
    let minutes = settings.lock_minutes.to_string();
    set_text(unsafe { GetDlgItem(window, LOCK_MINUTES) }, &minutes);
    enable_tray_options(window);
}

/// Shows settings that came from a file, if the window is open.
pub fn reload(settings: &Settings) {
    if !window().is_null() {
        show_settings(window(), settings);
    }
}

fn show_encryption(window: HWND, is_on: bool) {
    let (state, button) = if is_on {
        (
            "Encryption is on for titles, text, groups and pins. Settings, hotkeys and the number \
             and size of snippets stay readable. Text you paste is not encrypted on the clipboard.",
            "Turn &off encryption...",
        )
    } else {
        (
            "Encryption is off. The snippets are plain text that anyone who can open the file can \
             read, so keep passwords in a password manager.",
            "Turn &on encryption...",
        )
    };
    unsafe {
        set_text(GetDlgItem(window, ENCRYPTION), state);
        set_text(GetDlgItem(window, ENCRYPT), button);
        for id in [PASSWORD, LOCK_LABEL, LOCK_MINUTES, LOCK_UNIT] {
            EnableWindow(GetDlgItem(window, id), is_on as i32);
        }
    }
}

/// These work at once, without Save, because they ask on their own.
fn run_encryption(window: HWND, command: i32) {
    let is_on = || panel::with_library(|library| library.vault().is_some()) == Some(true);
    match (command, is_on()) {
        (PASSWORD, _) => encryption::change_password(window),
        (_, true) => encryption::turn_off(window),
        (_, false) => encryption::turn_on(window),
    }
    show_encryption(window, is_on());
}

pub fn close() {
    if !window().is_null() {
        FORM.with(Form::close_over_owner);
    }
}

pub fn pretranslate(message: &MSG) -> bool {
    let window = window();
    !window.is_null()
        && unsafe { IsChild(window, message.hwnd) } != 0
        && keybox::pretranslate(message, |id, combo| used_by(window, id, combo))
}

/// True if a box has these keys, saved or not.
pub fn uses_keys(combo: Combo) -> bool {
    let window = window();
    !window.is_null() && (KEY_BOXES..=LAST_KEY_BOX).any(|id| keybox::get(window, id) == Some(combo))
}

/// Looks at the boxes as they are now, not at the saved keys.
fn used_by(window: HWND, id: i32, combo: Combo) -> Option<String> {
    let actions = ActionKeys::default().list();
    (KEY_BOXES..)
        .zip(actions)
        .find(|(other, _)| *other != id && keybox::get(window, *other) == Some(combo))
        .map(|(_, (name, _))| format!("\"{name}\""))
        .or_else(|| panel::snippet_using(combo, None))
}

fn check(window: HWND, id: i32, on: bool) {
    unsafe { CheckDlgButton(window, id, if on { BST_CHECKED } else { BST_UNCHECKED }) };
}

fn is_checked(window: HWND, id: i32) -> bool {
    unsafe { IsDlgButtonChecked(window, id) == BST_CHECKED }
}

fn enable_tray_options(window: HWND) {
    let on = is_checked(window, TRAY) as i32;
    for id in [STARTUP, PASTE, COPY, RESTORE] {
        unsafe { EnableWindow(GetDlgItem(window, id), on) };
    }
}

fn restore_default_keys(window: HWND) {
    let defaults = ActionKeys::default().list();
    let mut skipped = Vec::new();
    // This app's own hotkeys would look taken.
    hotkeys::suspend(true);
    for (id, (name, keys)) in (KEY_BOXES..).zip(defaults) {
        let free = keys.filter(|combo| {
            panel::snippet_using(*combo, None).is_none() && hotkeys::is_available(*combo)
        });
        keybox::set(window, id, free);
        if let (Some(combo), None) = (keys, free) {
            skipped.push(format!("{name}: {combo}"));
        }
    }
    hotkeys::suspend(false);
    if !skipped.is_empty() {
        show_error(
            window,
            &format!(
                "These default keys are already used elsewhere, so their boxes were left empty:\n\n{}",
                skipped.join("\n")
            ),
        );
    }
}

fn save(window: HWND) {
    let stay_in_tray = is_checked(window, TRAY);
    let minutes = unsafe { GetDlgItem(window, LOCK_MINUTES) };
    let Some(lock_minutes) = get_text(minutes)
        .parse()
        .ok()
        .filter(|minutes| *minutes <= MOST_LOCK_MINUTES)
    else {
        show_error(
            window,
            &format!(
                "Type the minutes until locking, from 0 to {MOST_LOCK_MINUTES}. 0 means never."
            ),
        );
        unsafe { SetFocus(minutes) };
        return;
    };
    let settings = Settings {
        stay_in_tray,
        copy_only: is_checked(window, COPY),
        restore_clipboard: is_checked(window, RESTORE),
        lock_minutes,
        keys: ActionKeys::from_list(std::array::from_fn(|at| {
            keybox::get(window, KEY_BOXES + at as i32)
        })),
    };
    let start_with_windows = stay_in_tray && is_checked(window, STARTUP);
    if !panel::save_settings(window, settings) {
        return;
    }
    if (start_with_windows || startup::is_on())
        && let Err(error) = startup::set(start_with_windows)
    {
        show_error(
            window,
            &format!(
                "Your settings were saved, but \"Start with Windows\" could not be changed.\n\n{error}"
            ),
        );
    }
    close();
}

fn add_controls(window: HWND) {
    let checkbox = WS_TABSTOP | WS_GROUP | BS_AUTOCHECKBOX as u32;
    let radio = BS_AUTORADIOBUTTON as u32;
    let button = |id, text, style| add_control(window, "BUTTON", text, style, 0, id);
    let label = |id, text, style| add_control(window, "STATIC", text, style, 0, id);
    button(TRAY, "Stay in the system &tray, so hotkeys work", checkbox);
    button(
        STARTUP,
        "Start with &Windows (adds one registry entry outside the app's folder)",
        checkbox,
    );
    label(
        CHOOSE_LABEL,
        "When you choose a snippet while the app is in the tray:",
        WS_GROUP,
    );
    button(
        PASTE,
        "&Paste it into the last window",
        radio | WS_TABSTOP | WS_GROUP,
    );
    button(COPY, "&Copy it only", radio);
    button(
        RESTORE,
        "Put the &earlier clipboard text back after pasting",
        checkbox,
    );
    label(KEYS_HINT, HINT, WS_GROUP);
    for (at, (name, _)) in (0..).zip(ActionKeys::default().list()) {
        label(KEY_LABELS + at, name, 0);
        keybox::add(window, KEY_BOXES + at);
    }
    let push = WS_TABSTOP | BS_PUSHBUTTON as u32;
    label(ENCRYPTION, "", WS_GROUP);
    button(ENCRYPT, "", push);
    button(PASSWORD, "Ch&ange password...", push);
    label(LOCK_LABEL, "&Lock after", 0);
    let number = WS_TABSTOP | WS_BORDER | (ES_NUMBER | ES_CENTER) as u32;
    let minutes = add_control(window, "EDIT", "", number, 0, LOCK_MINUTES);
    unsafe { SendMessageW(minutes, EM_LIMITTEXT, 4, 0) };
    label(LOCK_UNIT, "minutes unused", 0);
    label(NOTE, "", SS_NOTE);
    button(DEFAULTS, "&Default keys", push);
    button(IMPORT, "&Import...", push);
    button(EXPORT, "E&xport...", push);
    button(IDOK, "&Save", WS_TABSTOP | BS_DEFPUSHBUTTON as u32);
    button(IDCANCEL, "Cancel", push);
}

fn layout(window: HWND, dpi: u32) {
    let px = |value| scale(value, dpi);
    let (width, height) = client_size(window);
    let margin = px(MARGIN);
    let wide = width - 2 * margin;
    let line = px(20);
    let mut y = margin;
    for (id, indent, gap) in [
        (TRAY, 0, 2),
        (STARTUP, 18, 10),
        (CHOOSE_LABEL, 0, 0),
        (PASTE, 18, 0),
        (COPY, 18, 2),
        (RESTORE, 0, 10),
    ] {
        place(window, id, margin + px(indent), y, wide - px(indent), line);
        y += line + px(gap);
    }
    place(window, KEYS_HINT, margin, y, wide, px(64));
    y += px(70);
    let (label, row) = (px(112), px(23));
    let column = (wide + px(GAP)) / 2;
    for at in 0..7 {
        let x = margin + column * (at / 4);
        let row_y = y + (row + px(6)) * (at % 4);
        place(
            window,
            KEY_LABELS + at,
            x,
            row_y + px(3),
            label,
            row - px(3),
        );
        let box_width = column - px(GAP) - label;
        place(window, KEY_BOXES + at, x + label, row_y, box_width, row);
    }
    y += (row + px(6)) * 4 + px(6);
    let (button_width, button_height) = (px(BUTTON_WIDTH), px(BUTTON_HEIGHT));
    place(window, ENCRYPTION, margin, y, wide, px(50));
    y += px(54);
    let mut x = margin;
    for (id, width, height, down) in [
        (ENCRYPT, 140, BUTTON_HEIGHT, 0),
        (PASSWORD, 128, BUTTON_HEIGHT, 0),
        (LOCK_LABEL, 60, 20, 5),
        (LOCK_MINUTES, 44, 23, 2),
        (LOCK_UNIT, 90, 20, 5),
    ] {
        place(window, id, x, y + px(down), px(width), px(height));
        x += px(width + GAP);
    }
    y += px(BUTTON_HEIGHT + 10);
    let bottom = height - margin - button_height;
    place(window, NOTE, margin, y, wide, bottom - px(GAP) - y);
    let mut x = margin;
    for (id, width) in [(DEFAULTS, 94), (IMPORT, 78), (EXPORT, 78)] {
        place(window, id, x, bottom, px(width), button_height);
        x += px(width + GAP);
    }
    let cancel = width - margin - button_width;
    let save = cancel - px(GAP) - button_width;
    place(window, IDOK, save, bottom, button_width, button_height);
    place(
        window,
        IDCANCEL,
        cancel,
        bottom,
        button_width,
        button_height,
    );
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
            let (id, event) = ((wparam & 0xFFFF) as i32, (wparam >> 16) as u32);
            match id {
                IDOK => save(window),
                IDCANCEL => close(),
                DEFAULTS => restore_default_keys(window),
                TRAY => enable_tray_options(window),
                ENCRYPT | PASSWORD => run_encryption(window, id),
                IMPORT => transfer::import(window),
                EXPORT => transfer::export(window),
                KEY_BOXES..=LAST_KEY_BOX => keybox::focus_changed(event),
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            close();
            0
        }
        WM_NCDESTROY => {
            hotkeys::suspend(false);
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
