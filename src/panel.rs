//! The main panel. It is created when called and destroyed when closed, and
//! the snippets are in memory only while it is open.
//!
//! The keyboard stays in the search box: typing filters, the arrow keys choose,
//! Enter pastes (or copies, when the app does not stay in the tray).

use crate::form::*;
use crate::library::Library;
use crate::opening::{open_library, report_save_error};
use crate::search::Query;
use crate::snippet::Snippet;
use crate::storage::SaveError;
use crate::win::{APP_NAME, get_text, set_text, show_error, wide};
use crate::{app, clipboard, editor, paste};
use std::cell::RefCell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, GetSysColor, InvalidateRect,
};
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const LIST: i32 = 10;
const ADD: i32 = 11;
const EDIT: i32 = 12;
const DUPLICATE: i32 = 13;
const DELETE: i32 = 14;
const UNDO: i32 = 15;
const PASTE: i32 = 16;
const SEARCH: i32 = 17;
const SEARCH_LABEL: i32 = 18;

const BUTTONS: [(i32, &str); 6] = [
    (PASTE, "&Paste"),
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
    static FORM: Form = const { Form::new("ClipboardShelf.Panel", (568, 380), PASTE, layout) };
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
        label_paste_button();
        // The editor, if it is open, sits in front of the panel.
        unsafe { SetForegroundWindow(GetLastActivePopup(window())) };
        return Opened::Yes;
    }
    // First, because questions about the file would become the active window.
    paste::start_tracking();
    let Some(library) = open_library() else {
        paste::stop_tracking();
        return Opened::Cancelled;
    };
    OPEN.set(Some(Open {
        library,
        order: Vec::new(),
    }));
    let window = FORM.with(|form| form.create(APP_NAME, owner, null_mut(), SEARCH));
    if window.is_null() {
        OPEN.set(None);
        paste::stop_tracking();
        return Opened::Failed;
    }
    label_paste_button();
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
            let window = window();
            refresh(window, select);
            // A new snippet that the search hides would look lost.
            if select.is_some() && selected(window) != select {
                set_text(unsafe { GetDlgItem(window, SEARCH) }, "");
                refresh(window, select);
            }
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
    let query = Query::new(&get_text(unsafe { GetDlgItem(window, SEARCH) }));
    let Some((count, row)) = OPEN.with_borrow_mut(|open| {
        let open = open.as_mut()?;
        open.order = open.library.find(&query);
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
            (PASTE, has_selection),
            (EDIT, has_selection),
            (DUPLICATE, has_selection),
            (DELETE, has_selection),
            (UNDO, can_undo),
        ] {
            let button = GetDlgItem(window, id);
            // A disabled button would keep the keyboard and ignore it.
            if !enabled && GetFocus() == button {
                SetFocus(GetDlgItem(window, SEARCH));
            }
            EnableWindow(button, enabled as i32);
        }
    }
}

/// Copies the selected snippet, then pastes it (tray mode) or closes.
fn paste_selected(window: HWND) {
    let Some(id) = selected(window) else { return };
    let copied = OPEN.with_borrow(|open| {
        let snippet = open.as_ref()?.library.get(id)?;
        Some(clipboard::set_text(window, &snippet.text))
    });
    match copied {
        Some(Ok(())) if app::is_tray_mode() => paste::begin(),
        Some(Ok(())) => {
            try_close();
        }
        Some(Err(error)) => show_error(
            window,
            &format!(
                "The clipboard could not be used. Another program may be holding it. Try again.\n\n{error}"
            ),
        ),
        None => {}
    }
}

fn label_paste_button() {
    let label = if app::is_tray_mode() {
        "&Paste"
    } else {
        "&Copy"
    };
    set_text(unsafe { GetDlgItem(window(), PASTE) }, label);
}

/// Sends keys to where the user expects them. True: the message is used up.
pub fn pretranslate(message: &MSG) -> bool {
    let window = window();
    if window.is_null() {
        return false;
    }
    let search = unsafe { GetDlgItem(window, SEARCH) };
    let list = list(window);
    unsafe {
        // Arrow keys move through the list while the search box is active.
        if message.hwnd == search
            && message.message == WM_KEYDOWN
            && matches!(message.wParam as u16, VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT)
        {
            SendMessageW(list, message.message, message.wParam, message.lParam);
            return true;
        }
        // Typing while the list is active continues the search.
        if message.hwnd == list && message.message == WM_CHAR && message.wParam > 0x20 {
            SetFocus(search);
            SendMessageW(search, EM_SETSEL, usize::MAX, -1);
            SendMessageW(search, WM_CHAR, message.wParam, message.lParam);
            return true;
        }
    }
    false
}

fn select_first(window: HWND) {
    unsafe {
        let mut item: LVITEMW = zeroed();
        item.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
        item.state = item.stateMask;
        SendMessageW(
            list(window),
            LVM_SETITEMSTATE,
            0,
            &item as *const _ as LPARAM,
        );
    }
}

fn run(window: HWND, command: i32) {
    if paste::is_busy() {
        return;
    }
    match command {
        PASTE => paste_selected(window),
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
    let edit = WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32;
    // Takes no space. Screen readers use it as the name of the search box.
    add_control(window, "STATIC", "&Search", 0, 0, SEARCH_LABEL);
    let search = add_control(window, "EDIT", "", edit, 0, SEARCH);
    let hint = wide("Type to search titles, text and groups");
    unsafe { SendMessageW(search, EM_SETCUEBANNER, 1, hint.as_ptr() as LPARAM) };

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
        let kind = if id == PASTE {
            BS_DEFPUSHBUTTON
        } else {
            BS_PUSHBUTTON
        };
        add_control(window, "BUTTON", label, WS_TABSTOP | kind as u32, 0, id);
    }
}

fn layout(window: HWND, dpi: u32) {
    let px = |value| scale(value, dpi);
    let (width, height) = client_size(window);
    let (margin, gap) = (px(MARGIN), px(GAP));
    let (button_width, button_height) = (px(BUTTON_WIDTH), px(BUTTON_HEIGHT));
    let bottom = height - margin - button_height;
    let list_width = width - 2 * margin;
    let row = px(23);
    place(window, SEARCH, margin, margin, list_width, row);
    let top = margin + row + gap;
    place(window, LIST, margin, top, list_width, bottom - gap - top);
    let mut x = margin;
    for (id, _) in BUTTONS {
        place(window, id, x, bottom, button_width, button_height);
        x += button_width + gap;
    }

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

/// Gives the selected row its full color while the search box has the keyboard.
/// Windows would draw it pale grey, but it is the row that Enter pastes.
unsafe fn draw_row(window: HWND, draw: *mut NMLVCUSTOMDRAW) -> LRESULT {
    unsafe {
        match (*draw).nmcd.dwDrawStage {
            CDDS_PREPAINT => CDRF_NOTIFYITEMDRAW as LRESULT,
            CDDS_ITEMPREPAINT if selected_row(window) == Some((*draw).nmcd.dwItemSpec) => {
                (*draw).clrText = GetSysColor(COLOR_HIGHLIGHTTEXT);
                (*draw).clrTextBk = GetSysColor(COLOR_HIGHLIGHT);
                // Otherwise Windows paints its own selection color on top.
                (*draw).nmcd.uItemState &= !CDIS_SELECTED;
                CDRF_NEWFONT as LRESULT
            }
            _ => CDRF_DODEFAULT as LRESULT,
        }
    }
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
                let text = "Nothing here. Choose Add to store a snippet.";
                fill(
                    markup.szMarkup.as_mut_ptr(),
                    markup.szMarkup.len() as i32,
                    text,
                );
                1
            }
            NM_CUSTOMDRAW => draw_row(window, header as *mut NMLVCUSTOMDRAW),
            LVN_ITEMCHANGED => {
                update_buttons(window);
                0
            }
            NM_DBLCLK => {
                run(window, PASTE);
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
            let (command, event) = ((wparam & 0xFFFF) as i32, (wparam >> 16) as u32);
            if command == SEARCH {
                if event == EN_CHANGE {
                    select_first(window);
                    refresh(window, None);
                }
            } else {
                run(window, command);
            }
            0
        }
        WM_CLOSE => {
            try_close();
            0
        }
        WM_NCDESTROY => {
            paste::stop_tracking();
            OPEN.set(None);
            app::panel_closed();
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
