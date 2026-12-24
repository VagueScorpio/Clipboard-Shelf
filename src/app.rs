//! The hidden host window, the app's running mode and the message loop.

use crate::args::Mode;
use crate::combo::Combo;
use crate::hotkeys::Action;
use crate::instance::ACKNOWLEDGED;
use crate::library::hotkeys as snippet_hotkeys;
use crate::panel::Opened;
use crate::settings::Settings;
use crate::storage::Contents;
use crate::win::{ask, instance, is_prompting, show_error, wide};
use crate::{
    capture, editor, fill, hotkeys, lock, opening, panel, paste, prompt, settings_window, tray,
};
use std::cell::Cell;
use std::mem::zeroed;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Shell::NIN_SELECT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const HOST_CLASS: &str = "ClipboardShelf.Host";
/// Sent by a second launch. wparam is 1 when it was started with `--tray`.
pub const WM_SHOW_REQUEST: u32 = WM_APP + 2;
/// Sent by the tray icon when the user presses Enter or Space on it.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

thread_local! {
    static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
    static MODE: Cell<Mode> = const { Cell::new(Mode::AsNeeded) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
}

/// Runs until the user exits. Returns false if Windows refused to start it.
pub fn run(mode: Mode) -> bool {
    MODE.set(mode);
    let is_ready = create_host()
        && panel::register()
        && editor::register()
        && settings_window::register()
        && fill::register()
        && prompt::register();
    if !is_ready {
        return false;
    }
    match mode {
        Mode::Tray => {
            tray::add(HOST.get());
            load_hotkeys();
        }
        Mode::AsNeeded => match panel::open() {
            Opened::Yes => {}
            // With the tray setting on, it waits there, still locked.
            Opened::Cancelled if is_tray_mode() => {}
            Opened::Cancelled => return true,
            Opened::Failed => {
                leave_tray();
                return false;
            }
        },
    }
    message_loop();
    lock::forget();
    true
}

/// A real but never shown window. A message-only window would miss the
/// TaskbarCreated broadcast that follows an Explorer restart.
fn create_host() -> bool {
    let class_name = wide(HOST_CLASS);
    unsafe {
        TASKBAR_CREATED.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        let mut class: WNDCLASSW = zeroed();
        class.lpfnWndProc = Some(host_proc);
        class.hInstance = instance();
        class.lpszClassName = class_name.as_ptr();
        if RegisterClassW(&class) == 0 {
            return false;
        }
        let host = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance(),
            null(),
        );
        HOST.set(host);
        !host.is_null()
    }
}

/// Sleeps inside GetMessageW until Windows has something to deliver.
fn message_loop() {
    unsafe {
        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if matches!(
                message.message,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_LBUTTONDOWN | WM_MOUSEWHEEL | WM_HOTKEY
            ) {
                lock::touch();
            }
            // Gives the windows Tab, Enter and Esc handling.
            if editor::pretranslate(&message)
                || fill::pretranslate(&message)
                || settings_window::pretranslate(&message)
                || panel::pretranslate(&message)
            {
                continue;
            }
            let forms = [
                editor::window(),
                settings_window::window(),
                fill::window(),
                panel::window(),
            ];
            if forms
                .into_iter()
                .any(|form| !form.is_null() && IsDialogMessageW(form, &message) != 0)
            {
                continue;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

pub fn host() -> HWND {
    HOST.get()
}

pub fn is_tray_mode() -> bool {
    MODE.get() == Mode::Tray
}

/// An owned window gets no taskbar button, so in tray mode the host owns the
/// password window. The panel has no owner, so it can be minimized to the taskbar.
pub fn prompt_owner() -> HWND {
    if is_tray_mode() {
        HOST.get()
    } else {
        null_mut()
    }
}

/// True if the panel is open afterwards.
fn open_panel() -> bool {
    // A question about the snippets is already on screen.
    if is_prompting() {
        let question = prompt::window();
        if !question.is_null() {
            unsafe { SetForegroundWindow(question) };
        }
        return false;
    }
    match panel::open() {
        Opened::Yes => true,
        Opened::Cancelled => false,
        Opened::Failed => {
            show_error(null_mut(), "Windows could not open the panel.");
            false
        }
    }
}

fn enter_tray() {
    if !is_tray_mode() {
        MODE.set(Mode::Tray);
        tray::add(HOST.get());
    }
}

fn leave_tray() {
    if is_tray_mode() {
        MODE.set(Mode::AsNeeded);
        tray::remove(HOST.get());
    }
}

/// Reads the hotkeys before the panel was ever open.
fn load_hotkeys() {
    match opening::peek() {
        Some(contents) => hotkeys::set(wanted_hotkeys(&contents)),
        None => tray::notify(
            HOST.get(),
            "Your snippets could not be read, so hotkeys are off. Open the panel to see why.",
        ),
    }
}

/// The hotkeys the file asks for. They work only in tray mode.
pub fn wanted_hotkeys(contents: &Contents) -> Vec<(Combo, Action)> {
    let mut wanted = Vec::new();
    if is_tray_mode() {
        let keys = &contents.settings.keys;
        wanted.extend(keys.open.map(|combo| (combo, Action::Open)));
        wanted.extend(keys.add.map(|combo| (combo, Action::AddFromClipboard)));
        wanted.extend(keys.new.map(|combo| (combo, Action::New)));
        let snippets = snippet_hotkeys(contents).into_iter();
        wanted.extend(snippets.map(|(combo, id)| (combo, Action::Paste(id))));
    }
    wanted
}

/// Called when the file was read. The setting can start tray mode here, but it
/// does not end it, because `--tray` may have started it.
pub fn contents_loaded(contents: &Contents) {
    if contents.settings.stay_in_tray {
        enter_tray();
    }
    hotkeys::set(wanted_hotkeys(contents));
}

/// Called when the user saved Settings.
pub fn settings_saved(settings: &Settings) {
    if lock::is_unlocked() {
        lock::set_minutes(settings.lock_minutes);
    }
    if settings.stay_in_tray {
        enter_tray();
    } else {
        leave_tray();
    }
}

fn run_hotkey(action: Action) {
    if action == Action::AddFromClipboard {
        capture::from_anywhere();
        return;
    }
    if is_prompting() {
        return;
    }
    match action {
        Action::AddFromClipboard => {}
        Action::Open => {
            open_panel();
        }
        Action::New => {
            if open_panel() {
                panel::add_new();
            }
        }
        Action::Paste(id) => panel::paste_by_hotkey(id),
    }
}

/// Called by the panel after its window is gone.
pub fn panel_closed() {
    if MODE.get() == Mode::AsNeeded && !lock::is_locking() {
        unsafe { PostQuitMessage(0) };
    }
}

/// Called after a lock closed the panel. Without the tray there is nothing to
/// wait in, so ask for the password at once.
pub fn panel_locked() {
    if !is_tray_mode() && !open_panel() && !is_tray_mode() {
        unsafe { PostQuitMessage(0) };
    }
}

fn exit() {
    if is_prompting() || !panel::try_close() {
        return;
    }
    if editor::has_draft()
        && ask(
            null_mut(),
            "A snippet that you were editing when the app locked is not saved. Exit anyway?",
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
    {
        return;
    }
    fill::close_alone();
    leave_tray();
    unsafe { PostQuitMessage(0) };
}

unsafe extern "system" fn host_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        tray::WM_TRAY => {
            match (lparam & 0xFFFF) as u32 {
                WM_LBUTTONDBLCLK | NIN_KEYSELECT => {
                    open_panel();
                }
                WM_CONTEXTMENU => {
                    let x = (wparam & 0xFFFF) as i16;
                    let y = (wparam >> 16 & 0xFFFF) as i16;
                    tray::show_menu(
                        window,
                        x.into(),
                        y.into(),
                        hotkeys::is_paused(),
                        lock::is_unlocked(),
                    );
                }
                _ => {}
            }
            0
        }
        WM_SHOW_REQUEST => {
            if wparam == 1 {
                // Opening the panel below also turns the hotkeys on.
                enter_tray();
            }
            // Answer first, so a slow panel cannot make the sender time out.
            unsafe { ReplyMessage(ACKNOWLEDGED) };
            open_panel();
            ACKNOWLEDGED
        }
        WM_COMMAND => {
            match (wparam & 0xFFFF) as u32 {
                tray::CMD_OPEN => {
                    open_panel();
                }
                tray::CMD_ADD_CLIPBOARD => capture::from_anywhere(),
                tray::CMD_SETTINGS => {
                    if open_panel() {
                        panel::open_settings();
                    }
                }
                tray::CMD_IMPORT => {
                    if open_panel() {
                        panel::import_file();
                    }
                }
                tray::CMD_EXPORT => {
                    if open_panel() {
                        panel::export_file();
                    }
                }
                tray::CMD_PAUSE_HOTKEYS => hotkeys::toggle_pause(),
                tray::CMD_LOCK => lock::request(),
                tray::CMD_EXIT => exit(),
                _ => {}
            }
            0
        }
        WM_HOTKEY => {
            if let Some(action) = hotkeys::action(wparam) {
                run_hotkey(action);
            }
            0
        }
        lock::WM_LOCK => {
            lock::run();
            0
        }
        WM_WTSSESSION_CHANGE => {
            if wparam as u32 == WTS_SESSION_LOCK {
                lock::request();
            }
            0
        }
        WM_POWERBROADCAST => {
            if wparam as u32 == PBT_APMSUSPEND {
                lock::request();
            }
            1
        }
        WM_TIMER if wparam == lock::TIMER => {
            lock::time_is_up();
            0
        }
        WM_TIMER if wparam == paste::RESTORE_TIMER => {
            paste::restore();
            0
        }
        WM_TIMER if wparam == paste::TIMER => {
            paste::step();
            0
        }
        _ if message == TASKBAR_CREATED.get() && message != 0 => {
            if MODE.get() == Mode::Tray {
                tray::add(window);
            }
            0
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
