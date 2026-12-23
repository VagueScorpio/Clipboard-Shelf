//! The window for adding or changing one snippet. The panel is disabled while
//! it is open.

use crate::form::*;
use crate::settings::Keys;
use crate::snippet::{Snippet, for_text_box, from_text_box, title_from};
use crate::vault::{Bytes, Key, open_snippet, seal_snippet};
use crate::win::{ask, get_text, set_text, show_error, wide};
use crate::{hotkeys, keybox, panel};
use std::cell::RefCell;
use std::mem::take;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use zeroize::Zeroizing;

const TITLE_LABEL: i32 = 20;
const TITLE: i32 = 21;
const GROUP_LABEL: i32 = 22;
const GROUP: i32 = 23;
const TEXT_LABEL: i32 = 24;
const TEXT: i32 = 25;
const PINNED: i32 = 26;
const HOTKEY_LABEL: i32 = 27;
const HOTKEY: i32 = 28;
const HOTKEY_HINT: i32 = 29;
const BLANKS: i32 = 65;

struct Editing {
    /// None while adding.
    id: Option<u64>,
    original: Snippet,
    hotkey: Keys,
}

/// Unsaved work from an editor that a lock closed. The text is encrypted.
struct Kept {
    id: Option<u64>,
    hotkey: Keys,
    sealed: Bytes,
}

/// The same after unlocking.
pub struct Draft {
    pub id: Option<u64>,
    hotkey: Keys,
    fields: Snippet,
}

const DRAFT: &str = "unsaved text";

thread_local! {
    static KEPT: RefCell<Option<Kept>> = const { RefCell::new(None) };
    static FORM: Form = const { Form::new("ClipboardShelf.Editor", (480, 438), IDOK, layout) };
    static EDITING: RefCell<Option<Editing>> = const { RefCell::new(None) };
}

pub fn window() -> HWND {
    FORM.with(Form::window)
}

pub fn register() -> bool {
    FORM.with(|form| form.register(Some(window_proc)))
}

/// `groups` are the names to choose from.
pub fn open(owner: HWND, id: Option<u64>, original: Snippet, hotkey: Keys, groups: &[String]) {
    let title = if id.is_some() {
        "Edit snippet"
    } else {
        "Add snippet"
    };
    let window = FORM.with(|form| form.create(title, owner, owner, TITLE));
    if window.is_null() {
        show_error(owner, "Windows could not open the editor.");
        return;
    }
    unsafe {
        let group = GetDlgItem(window, GROUP);
        for name in groups {
            SendMessageW(group, CB_ADDSTRING, 0, wide(name).as_ptr() as LPARAM);
        }
        fill_fields(window, &original);
        EnableWindow(owner, 0);
    }
    keybox::set(window, HOTKEY, hotkey);
    EDITING.set(Some(Editing {
        id,
        original,
        hotkey,
    }));
    FORM.with(Form::show);
}

/// Fills the hotkey box. True: the message is used up.
pub fn pretranslate(message: &MSG) -> bool {
    let window = window();
    !window.is_null()
        && unsafe { IsChild(window, message.hwnd) } != 0
        && keybox::pretranslate(message, |_, combo| {
            let id = EDITING.with_borrow(|editing| editing.as_ref()?.id);
            panel::action_using(combo).or_else(|| panel::snippet_using(combo, id))
        })
}

/// Encrypts what is typed, so that it survives a lock. The window stays open.
pub fn keep_draft(key: &Key) {
    let window = window();
    if window.is_null() || !is_changed(window) {
        return;
    }
    let id = EDITING.with_borrow(|editing| editing.as_ref().and_then(|editing| editing.id));
    let fields = typed(window);
    let hotkey = keybox::get(window, HOTKEY);
    KEPT.set(
        seal_snippet(key, DRAFT, &fields)
            .ok()
            .map(|sealed| Kept { id, hotkey, sealed }),
    );
}

pub fn has_draft() -> bool {
    KEPT.with_borrow(Option::is_some)
}

/// None: there is none, or it belongs to another file.
pub fn take_draft(key: &Key) -> Option<Draft> {
    let kept = KEPT.take()?;
    Some(Draft {
        id: kept.id,
        hotkey: kept.hotkey,
        fields: open_snippet(key, DRAFT, &kept.sealed)?,
    })
}

/// Puts a draft into the open editor. It still counts as unsaved.
pub fn show_draft(draft: &Draft) {
    let window = window();
    if !window.is_null() {
        fill_fields(window, &draft.fields);
        keybox::set(window, HOTKEY, draft.hotkey);
    }
}

/// The fields as they are now.
fn typed(window: HWND) -> Snippet {
    let mut snippet = Snippet::default();
    snippet.title = take(&mut *field(window, TITLE));
    snippet.group = take(&mut *field(window, GROUP));
    snippet.text = take(&mut *field(window, TEXT));
    snippet.pinned = is_checked(window, PINNED);
    snippet.has_blanks = is_checked(window, BLANKS);
    snippet
}

fn fill_fields(window: HWND, snippet: &Snippet) {
    unsafe {
        set_text(GetDlgItem(window, TITLE), &snippet.title);
        set_text(GetDlgItem(window, GROUP), &snippet.group);
        set_text(GetDlgItem(window, TEXT), &for_text_box(&snippet.text));
        for (id, on) in [(PINNED, snippet.pinned), (BLANKS, snippet.has_blanks)] {
            CheckDlgButton(window, id, if on { BST_CHECKED } else { BST_UNCHECKED });
        }
    }
}

/// Closes the editor, asking first if there are changes. False: still open.
pub fn try_close() -> bool {
    let window = window();
    if window.is_null() {
        return true;
    }
    if is_changed(window)
        && ask(
            window,
            "Discard your changes?",
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) != IDYES
    {
        return false;
    }
    FORM.with(Form::close_over_owner);
    true
}

fn field(window: HWND, id: i32) -> Zeroizing<String> {
    get_text(unsafe { GetDlgItem(window, id) })
}

fn is_checked(window: HWND, id: i32) -> bool {
    unsafe { IsDlgButtonChecked(window, id) == BST_CHECKED }
}

fn is_changed(window: HWND) -> bool {
    EDITING.with_borrow(|editing| {
        editing.as_ref().is_some_and(|editing| {
            let original = &editing.original;
            *field(window, TITLE) != original.title
                || *field(window, GROUP) != original.group
                || is_checked(window, PINNED) != original.pinned
                || is_checked(window, BLANKS) != original.has_blanks
                || keybox::get(window, HOTKEY) != editing.hotkey
                || field(window, TEXT) != for_text_box(&original.text)
        })
    })
}

fn save(window: HWND) {
    let edited = field(window, TEXT);
    if edited.is_empty() {
        show_error(window, "Type the text to save first.");
        unsafe { SetFocus(GetDlgItem(window, TEXT)) };
        return;
    }
    let Some((id, text)) = EDITING.with_borrow(|editing| {
        let editing = editing.as_ref()?;
        Some((editing.id, from_text_box(edited, &editing.original.text)))
    }) else {
        return;
    };
    let mut title = field(window, TITLE).trim().to_owned();
    if title.is_empty() {
        title = title_from(&text);
    }
    if title.is_empty() {
        title = "Untitled".to_owned();
    }
    let snippet = Snippet {
        title,
        text,
        group: field(window, GROUP).trim().to_owned(),
        pinned: is_checked(window, PINNED),
        has_blanks: is_checked(window, BLANKS),
    };
    // On failure the editor stays open, so no typing is lost.
    if panel::store(window, id, snippet, keybox::get(window, HOTKEY)) {
        FORM.with(Form::close_over_owner);
    }
}

fn add_controls(window: HWND) {
    let edit = WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32;
    let text = WS_TABSTOP
        | WS_BORDER
        | WS_VSCROLL
        | (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32;
    let button = WS_TABSTOP | BS_PUSHBUTTON as u32;
    add_control(window, "STATIC", "&Title", 0, 0, TITLE_LABEL);
    let title = add_control(window, "EDIT", "", edit, 0, TITLE);
    add_control(window, "STATIC", "&Group", 0, 0, GROUP_LABEL);
    let drop_down = WS_TABSTOP | WS_VSCROLL | (CBS_DROPDOWN | CBS_AUTOHSCROLL) as u32;
    let group = add_control(window, "COMBOBOX", "", drop_down, 0, GROUP);
    add_control(window, "STATIC", "&Hotkey", 0, 0, HOTKEY_LABEL);
    keybox::add(window, HOTKEY);
    let hint = "Click and press keys. Works in tray mode.";
    add_control(window, "STATIC", hint, 0, 0, HOTKEY_HINT);
    add_control(window, "STATIC", "Te&xt", 0, 0, TEXT_LABEL);
    let body = add_control(window, "EDIT", "", text, 0, TEXT);
    let check = WS_TABSTOP | BS_AUTOCHECKBOX as u32;
    let blanks = "Has &blanks: ask for {name} before pasting. {{name}} stays as {name}.";
    add_control(window, "BUTTON", blanks, check, 0, BLANKS);
    add_control(window, "BUTTON", "&Pin to the top", check, 0, PINNED);
    let default = WS_TABSTOP | BS_DEFPUSHBUTTON as u32;
    add_control(window, "BUTTON", "&Save", default, 0, IDOK);
    add_control(window, "BUTTON", "Cancel", button, 0, IDCANCEL);
    unsafe {
        let hint = wide("Leave blank to use the first line of the text");
        SendMessageW(title, EM_SETCUEBANNER, 1, hint.as_ptr() as LPARAM);
        SendMessageW(title, EM_LIMITTEXT, 200, 0);
        SendMessageW(group, CB_LIMITTEXT, 100, 0);
        // Zero lifts the default limit of 32,767 characters.
        SendMessageW(body, EM_LIMITTEXT, 0, 0);
        // Text boxes only break lines at CR LF, but some programs copy LF alone.
        // Windows before 10 version 1809 ignores this.
        let convert = ES_EX_CONVERT_EOL_ON_PASTE as usize;
        SendMessageW(body, EM_SETENDOFLINE, EC_ENDOFLINE_CRLF as usize, 0);
        SendMessageW(body, EM_SETEXTENDEDSTYLE, convert, convert as LPARAM);
    }
}

fn layout(window: HWND, dpi: u32) {
    let px = |value| scale(value, dpi);
    let (width, height) = client_size(window);
    let (margin, gap) = (px(MARGIN), px(GAP));
    let (label, row) = (px(48), px(23));
    let left = margin + label;
    let wide = width - left - margin;
    let nudge = px(3);
    let mut y = margin;
    for (label_id, id) in [(TITLE_LABEL, TITLE), (GROUP_LABEL, GROUP)] {
        place(window, label_id, margin, y + nudge, label, row - nudge);
        place(window, id, left, y, wide, row);
        y += row + gap;
    }
    // A drop-down selects its text when it is resized, which looks as if it had
    // the keyboard. A start of -1 selects nothing.
    unsafe { SendMessageW(GetDlgItem(window, GROUP), CB_SETEDITSEL, 0, 0xFFFF) };
    let box_width = px(150);
    place(window, HOTKEY_LABEL, margin, y + nudge, label, row - nudge);
    place(window, HOTKEY, left, y, box_width, row);
    let hint = left + box_width + gap;
    place(
        window,
        HOTKEY_HINT,
        hint,
        y + nudge,
        width - margin - hint,
        row - nudge,
    );
    y += row + gap;
    let (button_width, button_height) = (px(BUTTON_WIDTH), px(BUTTON_HEIGHT));
    let bottom = height - margin - button_height;
    place(window, TEXT_LABEL, margin, y + nudge, label, row - nudge);
    let blanks = bottom - gap - px(20);
    place(window, TEXT, left, y, wide, blanks - gap - y);
    place(window, BLANKS, left, blanks, wide, px(20));
    let cancel = width - margin - button_width;
    let save = cancel - gap - button_width;
    place(
        window,
        PINNED,
        left,
        bottom,
        save - gap - left,
        button_height,
    );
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
            match (wparam & 0xFFFF) as i32 {
                HOTKEY => keybox::focus_changed((wparam >> 16) as u32),
                IDOK => save(window),
                IDCANCEL => {
                    try_close();
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            try_close();
            0
        }
        WM_NCDESTROY => {
            EDITING.set(None);
            hotkeys::suspend(false);
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
