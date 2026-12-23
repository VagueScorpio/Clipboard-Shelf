//! Keeps the data key while the shelf is unlocked, and locks it again: from the
//! tray menu, when Windows locks or sleeps, and after a time without use.
//!
//! Windows reports the first three as events. The last uses one timer that
//! fires once, at the earliest moment the time could be up.

use crate::vault::{Key, Vault};
use crate::win::is_prompting;
use crate::{app, editor, fill, panel, prompt};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::RemoteDesktop::*;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const TIMER: usize = 3;
/// Asks the host window to lock.
pub const WM_LOCK: u32 = WM_APP + 3;

thread_local! {
    static OPEN: RefCell<Option<(Vault, Rc<Key>)>> = const { RefCell::new(None) };
    static LIMIT: Cell<Duration> = const { Cell::new(Duration::ZERO) };
    static LAST_USE: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Locking waits for a message box to end.
    static PENDING: Cell<bool> = const { Cell::new(false) };
    static LOCKING: Cell<bool> = const { Cell::new(false) };
    static SLEEP_EVENTS: Cell<HPOWERNOTIFY> = const { Cell::new(0) };
}

/// The data key, if this vault is unlocked.
pub fn key_for(vault: &Vault) -> Option<Rc<Key>> {
    OPEN.with_borrow(|open| {
        let (other, key) = open.as_ref()?;
        (other == vault).then(|| key.clone())
    })
}

pub fn key() -> Option<Rc<Key>> {
    OPEN.with_borrow(|open| open.as_ref().map(|(_, key)| key.clone()))
}

pub fn is_unlocked() -> bool {
    OPEN.with_borrow(Option::is_some)
}

/// True while the windows close because of a lock.
pub fn is_locking() -> bool {
    LOCKING.get()
}

/// Keeps the key until the next lock.
pub fn unlock(vault: Vault, key: Rc<Key>, minutes: u32) {
    if OPEN.replace(Some((vault, key))).is_none() {
        unsafe {
            WTSRegisterSessionNotification(app::host(), NOTIFY_FOR_THIS_SESSION);
            SLEEP_EVENTS.set(RegisterSuspendResumeNotification(
                app::host() as _,
                DEVICE_NOTIFY_WINDOW_HANDLE,
            ));
        }
    }
    set_minutes(minutes);
}

/// Called after the password changed. The key and the timer stay.
pub fn replace_vault(vault: Vault) {
    OPEN.with_borrow_mut(|open| {
        if let Some((old, _)) = open {
            *old = vault;
        }
    });
}

/// Wipes the key.
pub fn forget() {
    if OPEN.take().is_some() {
        unsafe {
            KillTimer(app::host(), TIMER);
            WTSUnRegisterSessionNotification(app::host());
            UnregisterSuspendResumeNotification(SLEEP_EVENTS.replace(0));
        }
    }
}

/// Lock after this many minutes without use. 0: never.
pub fn set_minutes(minutes: u32) {
    LIMIT.set(Duration::from_secs(60 * u64::from(minutes)));
    touch();
    unsafe { KillTimer(app::host(), TIMER) };
    if minutes > 0 && is_unlocked() {
        start_timer(LIMIT.get());
    }
}

/// Notes that the user is using the app.
pub fn touch() {
    LAST_USE.set(Some(Instant::now()));
}

fn start_timer(time: Duration) {
    // Rounded up, so that it never fires a moment too early.
    unsafe { SetTimer(app::host(), TIMER, time.as_millis() as u32 + 20, None) };
}

/// Called when the timer fires.
pub fn time_is_up() {
    unsafe { KillTimer(app::host(), TIMER) };
    let unused = LAST_USE.get().map_or(Duration::MAX, |last| last.elapsed());
    match LIMIT.get().checked_sub(unused) {
        Some(rest) if !rest.is_zero() => start_timer(rest),
        _ => request(),
    }
}

/// Locks as soon as the message loop is reached. Events can arrive in the
/// middle of other work, where closing the windows would do harm.
pub fn request() {
    if is_unlocked() {
        unsafe { PostMessageW(app::host(), WM_LOCK, 0, 0) };
    }
}

/// Called by the host window for `WM_LOCK`.
pub fn run() {
    let Some(key) = key() else { return };
    if is_prompting() {
        // Whatever is asked gets the answer Cancel. Then it locks.
        PENDING.set(true);
        unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(cancel_dialog), 0) };
        return;
    }
    LOCKING.set(true);
    editor::keep_draft(&key);
    fill::close_alone();
    let had_panel = panel::close_now();
    LOCKING.set(false);
    drop(key);
    forget();
    if had_panel {
        app::panel_locked();
    }
}

/// True if something must be cancelled so that the app can lock.
pub fn is_pending() -> bool {
    PENDING.get()
}

/// Called when the last message box or password window has ended.
pub fn prompting_ended() {
    if PENDING.take() {
        request();
    }
}

unsafe extern "system" fn cancel_dialog(window: HWND, _: LPARAM) -> i32 {
    if window == prompt::window() {
        unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
        return 1;
    }
    let mut name = [0u16; 16];
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    if String::from_utf16_lossy(&name[..length.max(0) as usize]) == "#32770" {
        unsafe { EndDialog(window, IDCANCEL as isize) };
    }
    1
}
