//! The main panel. It is created when called and destroyed when closed, and
//! the snippets are in memory only while it is open.
//!
//! The keyboard stays in the search box: typing filters, the arrow keys choose,
//! Enter pastes (or copies, when the app does not stay in the tray).

use crate::combo::{self, Combo};
use crate::form::*;
use crate::library::Library;
use crate::opening::{open_library, report_save_error};
use crate::search::Query;
use crate::settings::{Keys, Settings};
use crate::snippet::Snippet;
use crate::storage::SaveError;
use crate::win::{APP_NAME, get_text, set_text, show_error, wide};
use crate::{app, editor, hotkeys, paste, settings_window, tray};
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
const SETTINGS: i32 = 19;
/// These have no button, only keys.
const PIN: i32 = 60;
const COPY: i32 = 61;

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
pub fn open() -> Opened {
    if !window().is_null() {
        sync();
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
    app::contents_loaded(library.contents());
    OPEN.set(Some(Open {
        library,
        order: Vec::new(),
    }));
    let window = FORM.with(|form| form.create(APP_NAME, app::panel_owner(), null_mut(), SEARCH));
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

/// Matches the hotkeys and the button to the snippets and settings.
fn sync() {
    let wanted =
        OPEN.with_borrow(|open| Some(app::wanted_hotkeys(open.as_ref()?.library.contents())));
    if let Some(wanted) = wanted {
        hotkeys::set(wanted);
    }
    label_paste_button();
}

/// Closes the panel and its windows. False: the user kept unsaved changes.
pub fn try_close() -> bool {
    if !editor::try_close() {
        return false;
    }
    settings_window::close();
    let window = window();
    if !window.is_null() {
        unsafe { DestroyWindow(window) };
    }
    true
}

/// Saves what the editor holds. False: not saved, and the user was told.
pub fn store(editor: HWND, id: Option<u64>, snippet: Snippet, hotkey: Keys) -> bool {
    change(editor, |library| match id {
        Some(id) => library.update(id, snippet, hotkey).map(|()| Some(id)),
        None => library.add(snippet, hotkey).map(Some),
    })
}

/// False: not saved, and the user was told.
pub fn save_settings(owner: HWND, settings: Settings) -> bool {
    let selected = selected(window());
    let saved = settings.clone();
    if !change(owner, |library| {
        library.set_settings(settings).map(|()| selected)
    }) {
        return false;
    }
    app::settings_saved(&saved);
    sync();
    true
}

/// Names the snippet that uses these keys.
pub fn snippet_using(combo: Combo, except: Option<u64>) -> Option<String> {
    OPEN.with_borrow(|open| {
        let title = open.as_ref()?.library.snippet_using(combo, except)?;
        Some(format!("the snippet \"{title}\""))
    })
}

/// Names the action that uses these keys.
pub fn action_using(combo: Combo) -> Option<String> {
    let actions = OPEN.with_borrow(|open| Some(open.as_ref()?.library.settings().keys.list()))?;
    let (name, _) = actions.iter().find(|(_, keys)| *keys == Some(combo))?;
    Some(format!("\"{name}\""))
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
            sync();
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

fn copy_only() -> bool {
    OPEN.with_borrow(|open| {
        open.as_ref()
            .is_none_or(|open| open.library.settings().copy_only)
    })
}

/// None: the snippet is gone.
fn copy(library: &Library, id: u64, will_paste: bool) -> Option<std::io::Result<()>> {
    let snippet = library.get(id)?;
    let keep_earlier = will_paste && library.settings().restore_clipboard;
    Some(paste::copy(app::host(), &snippet.text, keep_earlier))
}

fn report_copy_error(owner: HWND, error: &std::io::Error) {
    show_error(
        owner,
        &format!(
            "The clipboard could not be used. Another program may be holding it. Try again.\n\n{error}"
        ),
    );
}

/// Copies a snippet, then pastes it or just closes the panel.
fn choose(window: HWND, id: u64, will_paste: bool) {
    let copied = OPEN.with_borrow(|open| copy(&open.as_ref()?.library, id, will_paste));
    match copied {
        Some(Ok(())) if will_paste => paste::begin(),
        Some(Ok(())) => {
            try_close();
        }
        Some(Err(error)) => report_copy_error(window, &error),
        None => {}
    }
}

/// Pastes a snippet into the window the user is working in.
pub fn paste_by_hotkey(id: u64) {
    if paste::is_busy() {
        return;
    }
    let window = window();
    if !window.is_null() && is_active(window) {
        // The user is in the panel itself, so act as if they chose it there.
        // While the editor or Settings is open, there is nowhere to paste.
        if unsafe { IsWindowEnabled(window) } != 0 {
            choose(window, id, will_paste());
        }
        return;
    }
    // The panel is usually closed, so read the snippets just for this.
    let is_open = OPEN.with_borrow(Option::is_some);
    let library = if is_open {
        None
    } else {
        let Some(library) = open_library() else {
            return;
        };
        app::contents_loaded(library.contents());
        Some(library)
    };
    let copied = OPEN.with_borrow(|open| {
        let library = library
            .as_ref()
            .or(open.as_ref().map(|open| &open.library))?;
        let combo = library.hotkey(id)?;
        let will_paste = !library.settings().copy_only;
        Some((combo, will_paste, copy(library, id, will_paste)?))
    });
    drop(library);
    match copied {
        Some((combo, true, Ok(()))) => paste::begin_here(combo.key),
        Some((_, false, Ok(()))) => tray::notify(app::host(), "Copied. Press Ctrl+V to paste."),
        Some((_, _, Err(error))) => report_copy_error(null_mut(), &error),
        None => tray::notify(app::host(), "That snippet no longer exists."),
    }
}

/// True if this window or one it owns is in front.
fn is_active(window: HWND) -> bool {
    let front = unsafe { GetForegroundWindow() };
    !front.is_null()
        && (front == window || front == editor::window() || front == settings_window::window())
}

/// Starts a new snippet, unless a window over the panel is already open.
pub fn add_new() {
    run(window(), ADD);
}

pub fn open_settings() {
    run(window(), SETTINGS);
}

fn will_paste() -> bool {
    app::is_tray_mode() && !copy_only()
}

fn label_paste_button() {
    let label = if will_paste() { "&Paste" } else { "&Copy" };
    set_text(unsafe { GetDlgItem(window(), PASTE) }, label);
}

/// The action whose keys were just pressed in the panel.
fn command_for(window: HWND, message: &MSG) -> Option<i32> {
    let is_key = matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN);
    if !is_key || (message.hwnd != window && unsafe { IsChild(window, message.hwnd) } == 0) {
        return None;
    }
    let combo = combo::pressed(message.wParam as u16);
    OPEN.with_borrow(|open| {
        let keys = &open.as_ref()?.library.settings().keys;
        [
            (keys.new, ADD),
            (keys.edit, EDIT),
            (keys.delete, DELETE),
            (keys.pin, PIN),
            (keys.copy, COPY),
        ]
        .into_iter()
        .find(|(keys, _)| *keys == Some(combo))
        .map(|(_, command)| command)
    })
}

/// Sends keys to where the user expects them. True: the message is used up.
pub fn pretranslate(message: &MSG) -> bool {
    let window = window();
    if window.is_null() {
        return false;
    }
    if let Some(command) = command_for(window, message) {
        run(window, command);
        return true;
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
    // Disabled means that the editor or Settings is open over it.
    if unsafe { IsWindowEnabled(window) } == 0 {
        return;
    }
    match command {
        PASTE | COPY => {
            if let Some(id) = selected(window) {
                choose(window, id, command == PASTE && will_paste());
            }
        }
        PIN => {
            if let Some(id) = selected(window) {
                change(window, |library| library.toggle_pin(id).map(|()| Some(id)));
            }
        }
        SETTINGS => {
            let found = OPEN.with_borrow(|open| {
                let library = &open.as_ref()?.library;
                Some((library.settings().clone(), library.file()))
            });
            if let Some((settings, file)) = found {
                settings_window::open(window, &settings, &file);
            }
        }
        ADD => editor::open(window, None, Snippet::default(), None),
        EDIT => {
            let Some(id) = selected(window) else { return };
            let found = OPEN.with_borrow(|open| {
                let library = &open.as_ref()?.library;
                Some((library.get(id)?.clone(), library.hotkey(id)))
            });
            if let Some((snippet, hotkey)) = found {
                editor::open(window, Some(id), snippet, hotkey);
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
    let push = WS_TABSTOP | BS_PUSHBUTTON as u32;
    add_control(window, "BUTTON", "Se&ttings", push, 0, SETTINGS);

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
    let settings = width - margin - button_width;
    place(window, SEARCH, margin, margin, settings - gap - margin, row);
    place(window, SETTINGS, settings, margin, button_width, row);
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
