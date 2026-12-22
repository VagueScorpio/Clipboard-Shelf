//! The main panel. It is created when called and destroyed when closed, and
//! the snippets are in memory only while it is open.
//!
//! Search and pasting arrive in phase 3. Until then Enter opens the editor.

use crate::form::*;
use crate::library::Library;
use crate::opening::{open_library, report_save_error};
use crate::snippet::Snippet;
use crate::storage::SaveError;
use crate::win::{APP_NAME, wide};
use crate::{app, editor};
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const LIST: i32 = 10;
const ADD: i32 = 11;
const EDIT: i32 = 12;
const DUPLICATE: i32 = 13;
const DELETE: i32 = 14;
const UNDO: i32 = 15;

const BUTTONS: [(i32, &str); 5] = [
    (ADD, "&Add"),
    (EDIT, "&Edit"),
    (DUPLICATE, "D&uplicate"),
    (DELETE, "&Delete"),
    (UNDO, "U&ndo delete"),
];

struct Open {
    library: Library,
    /// Ids in the order the list shows them.
    order: Vec<u64>,
}

thread_local! {
    static FORM: Form = const { Form::new("ClipboardShelf.Panel", (576, 380), EDIT, layout) };
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
}

pub enum Opened {
    Yes,
    /// The user was told why, or chose to stop.
    Cancelled,
    Failed,
}

/// The open panel, or null.
pub fn window() -> HWND {
    FORM.with(Form::window)
}

pub fn register() -> bool {
    FORM.with(|form| form.register(Some(window_proc)))
}

/// Opens the panel, or brings the open one to the front.
///
/// An owned window gets no taskbar button, so tray mode passes the host.
pub fn open(owner: HWND) -> Opened {
    if !window().is_null() {
        // The editor, if it is open, sits in front of the panel.
        unsafe { SetForegroundWindow(GetLastActivePopup(window())) };
        return Opened::Yes;
    }
    let Some(library) = open_library() else {
        return Opened::Cancelled;
    };
    OPEN.set(Some(Open {
        library,
        order: Vec::new(),
    }));
    let window = FORM.with(|form| form.create(APP_NAME, owner, null_mut(), LIST));
    if window.is_null() {
        OPEN.set(None);
        return Opened::Failed;
    }
    refresh(window, None);
    FORM.with(Form::show);
    Opened::Yes
}

/// Closes the panel and editor. False: the user kept unsaved changes.
pub fn try_close() -> bool {
    if !editor::try_close() {
        return false;
    }
    let window = window();
    if !window.is_null() {
        unsafe { DestroyWindow(window) };
    }
    true
}

/// Saves what the editor holds. False: not saved, and the user was told.
pub fn store(editor: HWND, id: Option<u64>, snippet: Snippet) -> bool {
    change(editor, |library| match id {
        Some(id) => library.update(id, snippet).map(|()| Some(id)),
        None => library.add(snippet).map(Some),
    })
}

/// Makes a change, then selects the snippet it returns.
fn change(
    owner: HWND,
    action: impl FnOnce(&mut Library) -> Result<Option<u64>, SaveError>,
) -> bool {
    // The borrow must end before any message box, which runs other messages.
    let result = OPEN.with_borrow_mut(|open| open.as_mut().map(|open| action(&mut open.library)));
    match result {
        Some(Ok(select)) => {
            refresh(window(), select);
            true
        }
        Some(Err(error)) => {
            report_save_error(owner, &error);
            false
        }
        None => false,
    }
}

fn list(window: HWND) -> HWND {
    unsafe { GetDlgItem(window, LIST) }
}

fn selected_row(window: HWND) -> Option<usize> {
    let row = unsafe {
        SendMessageW(
            list(window),
            LVM_GETNEXTITEM,
            usize::MAX,
            LVNI_SELECTED as LPARAM,
        )
    };
    usize::try_from(row).ok()
}

fn selected(window: HWND) -> Option<u64> {
    let row = selected_row(window)?;
    OPEN.with_borrow(|open| open.as_ref()?.order.get(row).copied())
}

/// Shows the current snippets. Selects `select`, or stays at the same row.
fn refresh(window: HWND, select: Option<u64>) {
    let row = selected_row(window).unwrap_or(0);
    let Some((count, row)) = OPEN.with_borrow_mut(|open| {
        let open = open.as_mut()?;
        open.order = open.library.order();
        let found = select.and_then(|id| open.order.iter().position(|other| *other == id));
        let last = open.order.len().saturating_sub(1);
        Some((open.order.len(), found.unwrap_or(row).min(last)))
    }) else {
        return;
    };
    unsafe {
        let list = list(window);
        SendMessageW(list, LVM_SETITEMCOUNT, count, 0);
        if count > 0 {
            let mut item: LVITEMW = zeroed();
            item.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
            item.state = item.stateMask;
            SendMessageW(list, LVM_SETITEMSTATE, row, &item as *const _ as LPARAM);
            SendMessageW(list, LVM_ENSUREVISIBLE, row, 0);
        }
        InvalidateRect(list, null(), 1);
    }
    update_buttons(window);
}

fn update_buttons(window: HWND) {
    let has_selection = selected_row(window).is_some();
    let can_undo =
        OPEN.with_borrow(|open| open.as_ref().is_some_and(|open| open.library.can_undo()));
    unsafe {
        for (id, enabled) in [
            (EDIT, has_selection),
            (DUPLICATE, has_selection),
            (DELETE, has_selection),
            (UNDO, can_undo),
        ] {
            let button = GetDlgItem(window, id);
            // A disabled button would keep the keyboard and ignore it.
            if !enabled && GetFocus() == button {
                SetFocus(list(window));
            }
            EnableWindow(button, enabled as i32);
        }
    }
}

fn run(window: HWND, command: i32) {
    match command {
        ADD => editor::open(window, None, Snippet::default()),
        EDIT => {
            let Some(id) = selected(window) else { return };
            let snippet = OPEN.with_borrow(|open| open.as_ref()?.library.get(id).cloned());
            if let Some(snippet) = snippet {
                editor::open(window, Some(id), snippet);
            }
        }
        DUPLICATE => {
            if let Some(id) = selected(window) {
                change(window, |library| library.duplicate(id));
            }
        }
        DELETE => {
            if let Some(id) = selected(window) {
                change(window, |library| library.delete(id).map(|()| None));
            }
        }
        UNDO => {
            change(window, Library::undo_delete);
        }
        IDCANCEL => {
            try_close();
        }
        _ => {}
    }
}

fn add_controls(window: HWND) {
    let style = WS_TABSTOP
        | WS_BORDER
        | LVS_REPORT
        | LVS_OWNERDATA
        | LVS_SINGLESEL
        | LVS_SHOWSELALWAYS
        | LVS_NOSORTHEADER;
    let list = add_control(window, "SysListView32", "Snippets", style, 0, LIST);
    unsafe {
        let extended = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER;
        SendMessageW(
            list,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            extended as usize,
            extended as LPARAM,
        );
        for (index, name) in ["Title", "Group"].into_iter().enumerate() {
            let mut name = wide(name);
            let mut column: LVCOLUMNW = zeroed();
            column.mask = LVCF_TEXT;
            column.pszText = name.as_mut_ptr();
            SendMessageW(
                list,
                LVM_INSERTCOLUMNW,
                index,
                &column as *const _ as LPARAM,
            );
        }
    }
    for (id, label) in BUTTONS {
        let kind = if id == EDIT {
            BS_DEFPUSHBUTTON
        } else {
            BS_PUSHBUTTON
        };
        add_control(window, "BUTTON", label, WS_TABSTOP | kind as u32, 0, id);
    }
    let close = WS_TABSTOP | BS_PUSHBUTTON as u32;
    add_control(window, "BUTTON", "Close", close, 0, IDCANCEL);
}

fn layout(window: HWND, dpi: u32) {
    let px = |value| scale(value, dpi);
    let (width, height) = client_size(window);
    let (margin, gap) = (px(MARGIN), px(GAP));
    let (button_width, button_height) = (px(BUTTON_WIDTH), px(BUTTON_HEIGHT));
    let bottom = height - margin - button_height;
    let list_width = width - 2 * margin;
    place(
        window,
        LIST,
        margin,
        margin,
        list_width,
        bottom - gap - margin,
    );
    let mut x = margin;
    for (id, _) in BUTTONS {
        place(window, id, x, bottom, button_width, button_height);
        x += button_width + gap;
    }
    let close = width - margin - button_width;
    place(window, IDCANCEL, close, bottom, button_width, button_height);

    let group = px(150);
    let title = list_width - group - px(22);
    for (column, width) in [title, group].into_iter().enumerate() {
        unsafe {
            SendMessageW(
                list(window),
                LVM_SETCOLUMNWIDTH,
                column,
                width.max(0) as LPARAM,
            )
        };
    }
}

/// Copies text into a buffer the list provides, cutting it to fit.
unsafe fn fill(buffer: *mut u16, length: i32, text: &str) {
    if buffer.is_null() || length <= 0 {
        return;
    }
    let buffer = unsafe { std::slice::from_raw_parts_mut(buffer, length as usize) };
    let mut used = 0;
    for character in text.chars() {
        if used + character.len_utf16() >= buffer.len() {
            break;
        }
        used += character.encode_utf16(&mut buffer[used..]).len();
    }
    buffer[used] = 0;
}

/// The list asks for text only when it draws a row and keeps no copy.
unsafe fn notify(window: HWND, header: *const NMHDR) -> LRESULT {
    unsafe {
        if (*header).idFrom != LIST as usize {
            return 0;
        }
        match (*header).code {
            LVN_GETDISPINFOW => {
                let item = &(*(header as *const NMLVDISPINFOW)).item;
                if item.mask & LVIF_TEXT != 0 {
                    OPEN.with_borrow(|open| {
                        let open = open.as_ref()?;
                        let id = open.order.get(item.iItem as usize)?;
                        let snippet = open.library.get(*id)?;
                        match item.iSubItem {
                            0 if snippet.pinned => fill(
                                item.pszText,
                                item.cchTextMax,
                                &format!("★ {}", snippet.title),
                            ),
                            0 => fill(item.pszText, item.cchTextMax, &snippet.title),
                            _ => fill(item.pszText, item.cchTextMax, &snippet.group),
                        }
                        Some(())
                    });
                }
                0
            }
            LVN_GETEMPTYMARKUP => {
                let markup = &mut *(header as *mut NMLVEMPTYMARKUP);
                markup.dwFlags = EMF_CENTERED;
                let text = "The shelf is empty. Choose Add to store your first snippet.";
                fill(
                    markup.szMarkup.as_mut_ptr(),
                    markup.szMarkup.len() as i32,
                    text,
                );
                1
            }
            LVN_ITEMCHANGED => {
                update_buttons(window);
                0
            }
            NM_DBLCLK => {
                run(window, EDIT);
                0
            }
            LVN_KEYDOWN => {
                let key = (*(header as *const NMLVKEYDOWN)).wVKey;
                if key == VK_DELETE {
                    run(window, DELETE);
                } else if key == b'Z' as u16 && GetKeyState(VK_CONTROL as i32) < 0 {
                    run(window, UNDO);
                }
                0
            }
            _ => 0,
        }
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
        WM_NOTIFY => unsafe { notify(window, lparam as *const NMHDR) },
        WM_COMMAND => {
            run(window, (wparam & 0xFFFF) as i32);
            0
        }
        WM_CLOSE => {
            try_close();
            0
        }
        WM_NCDESTROY => {
            OPEN.set(None);
            app::panel_closed();
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
