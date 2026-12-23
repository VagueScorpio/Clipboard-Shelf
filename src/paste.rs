//! Pasting into the window the user was working in.
//!
//! While the panel is open, Windows reports each change of the active window,
//! so the app knows where to paste. That needs no keyboard hook. A short timer
//! runs only during a paste.

use crate::{app, clipboard, fill, panel, tray};
use std::cell::{Cell, RefCell};
use std::io;
use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Said when the app copies without pasting.
pub const COPIED: &str = "Copied. Press Ctrl+V to paste.";

pub const TIMER: usize = 1;
pub const RESTORE_TIMER: usize = 2;
/// Windows never says when a program has read the clipboard, so allow it this
/// long before the earlier text goes back.
const RESTORE_MS: u32 = 1000;
const STEP_MS: u32 = 15;
const TIME_LIMIT: Duration = Duration::from_secs(3);
/// Clipboard history and similar programs read each new copy at once. A paste
/// that meets them finds the clipboard locked and is lost, so wait until it has
/// been free for this many timer steps in a row.
const QUIET_STEPS: u32 = 6;

#[derive(Clone, Copy)]
enum Stage {
    /// The panel, or the window for blanks, is still open, so that a held Enter
    /// key repeats there and not in the other window.
    ReleaseKeys,
    /// This app's window is closed and the other window is coming to the front.
    Activate,
}

#[derive(Clone, Copy)]
struct Job {
    target: HWND,
    stage: Stage,
    /// The hotkey's own key. Held down, it would type into the other window.
    key: u16,
    /// Timer steps in a row with the clipboard free.
    quiet: u32,
    deadline: Instant,
}

/// What was on the clipboard before the snippet.
struct Earlier {
    content: clipboard::Text,
    /// The clipboard still holds the snippet if this number is unchanged.
    sequence: u32,
}

thread_local! {
    static HOOK: Cell<HWINEVENTHOOK> = const { Cell::new(null_mut()) };
    /// The last window the user worked in, outside this app.
    static TARGET: Cell<HWND> = const { Cell::new(null_mut()) };
    static JOB: Cell<Option<Job>> = const { Cell::new(None) };
    static EARLIER: RefCell<Option<Earlier>> = const { RefCell::new(None) };
}

/// Notes the active window, then follows changes until the panel closes.
pub fn start_tracking() {
    // Reopening the panel cancels a paste that has not happened yet.
    finish();
    unsafe {
        TARGET.set(null_mut());
        remember(GetForegroundWindow());
        if TARGET.get().is_null() {
            // Opened from the taskbar or desktop: use the window below.
            EnumWindows(Some(find_window), 0);
        }
        if HOOK.get().is_null() {
            HOOK.set(SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            ));
        }
    }
}

pub fn stop_tracking() {
    let hook = HOOK.replace(null_mut());
    if !hook.is_null() {
        unsafe { UnhookWinEvent(hook) };
    }
}

/// True from choosing a snippet until Ctrl+V is sent.
pub fn is_busy() -> bool {
    JOB.get().is_some()
}

/// Puts a snippet on the clipboard. With `keep_earlier`, the text that was there
/// comes back after the paste.
///
/// With `private`, Windows keeps it out of clipboard history and other devices.
pub fn copy(owner: HWND, text: &str, keep_earlier: bool, private: bool) -> io::Result<()> {
    unsafe { KillTimer(app::host(), RESTORE_TIMER) };
    let waiting = EARLIER.take();
    let earlier = match waiting {
        _ if !keep_earlier => None,
        // The last snippet is still there, so keep the text from before it.
        Some(waiting) if waiting.sequence == clipboard::sequence() => Some(waiting.content),
        _ => clipboard::get_text(owner),
    };
    clipboard::set_text(owner, text, private)?;
    EARLIER.set(earlier.map(|content| Earlier {
        content,
        sequence: clipboard::sequence(),
    }));
    Ok(())
}

/// Called by the timer once, a moment after a paste.
pub fn restore() {
    unsafe { KillTimer(app::host(), RESTORE_TIMER) };
    if let Some(earlier) = EARLIER.take()
        && earlier.sequence == clipboard::sequence()
    {
        // If this fails, the snippet stays on the clipboard. Nothing is lost
        // that the user could still act on.
        let content = earlier.content;
        let _ = clipboard::set_text(app::host(), &content.text, content.private);
    }
}

/// Pastes the clipboard into the last active window, then closes the panel.
pub fn begin() {
    start(TARGET.get(), Stage::ReleaseKeys, 0);
}

/// The window the user is working in. Null for the desktop and the taskbar.
pub fn active_window() -> HWND {
    let window = unsafe { GetForegroundWindow() };
    if window.is_null() || is_shell(window) {
        null_mut()
    } else {
        window
    }
}

/// Pastes the clipboard into the active window, after a hotkey with this key.
pub fn begin_here(target: HWND, key: u16) {
    start(target, Stage::Activate, key);
}

/// Pastes the clipboard into this window, then closes the window for blanks.
pub fn begin_into(target: HWND) {
    start(target, Stage::ReleaseKeys, 0);
}

/// Closes the window that the paste started from.
fn close_source(stage: Stage) {
    if matches!(stage, Stage::ReleaseKeys) && !fill::close_alone() {
        panel::try_close();
    }
}

fn start(target: HWND, stage: Stage, key: u16) {
    let problem = if unsafe { IsWindow(target) } == 0 {
        Some("Copied. Click where you want the text, then press Ctrl+V.")
    } else if is_protected(target) {
        Some(
            "Copied, but that window runs as administrator and Windows blocks \
             pasting into it. Press Ctrl+V there yourself.",
        )
    } else {
        None
    };
    if let Some(problem) = problem {
        EARLIER.set(None);
        close_source(stage);
        unsafe { SetForegroundWindow(target) };
        tray::notify(app::host(), problem);
        return;
    }
    JOB.set(Some(Job {
        target,
        stage,
        key,
        deadline: Instant::now() + TIME_LIMIT,
        quiet: 0,
    }));
    unsafe { SetTimer(app::host(), TIMER, STEP_MS, None) };
}

/// Called by the timer until the paste is done or given up.
pub fn step() {
    let Some(mut job) = JOB.get() else { return };
    if Instant::now() > job.deadline {
        finish();
        EARLIER.set(None);
        close_source(job.stage);
        tray::notify(
            app::host(),
            "Copied, but not pasted. Press Ctrl+V to paste.",
        );
        return;
    }
    job.quiet = if clipboard::is_free(app::host()) {
        job.quiet + 1
    } else {
        0
    };
    JOB.set(Some(job));
    if keys_are_down(job.key) {
        return;
    }
    match job.stage {
        Stage::ReleaseKeys => {
            job.stage = Stage::Activate;
            JOB.set(Some(job));
            // Allowed because this app has the active window right now.
            unsafe { SetForegroundWindow(job.target) };
            close_source(Stage::ReleaseKeys);
        }
        Stage::Activate => {
            if job.quiet >= QUIET_STEPS && unsafe { GetForegroundWindow() } == job.target {
                finish();
                if send_ctrl_v() {
                    if EARLIER.with_borrow(Option::is_some) {
                        unsafe { SetTimer(app::host(), RESTORE_TIMER, RESTORE_MS, None) };
                    }
                } else {
                    EARLIER.set(None);
                    tray::notify(
                        app::host(),
                        "Copied, but not pasted. Press Ctrl+V to paste.",
                    );
                }
            }
        }
    }
}

fn finish() {
    JOB.set(None);
    unsafe { KillTimer(app::host(), TIMER) };
}

/// Held modifiers would turn Ctrl+V into another shortcut.
fn keys_are_down(key: u16) -> bool {
    [
        VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_RETURN, VK_LBUTTON, key,
    ]
    .into_iter()
    .any(|key| unsafe { GetAsyncKeyState(key as i32) } < 0)
}

fn send_ctrl_v() -> bool {
    let key = |code: u16, flags: u32| {
        let mut input: INPUT = unsafe { zeroed() };
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki = KEYBDINPUT {
            wVk: code,
            wScan: unsafe { MapVirtualKeyW(code as u32, MAPVK_VK_TO_VSC) } as u16,
            dwFlags: flags,
            time: 0,
            dwExtraInfo: 0,
        };
        input
    };
    let v = b'V' as u16;
    let inputs = [
        key(VK_CONTROL, 0),
        key(v, 0),
        key(v, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    let count = inputs.len() as u32;
    unsafe { SendInput(count, inputs.as_ptr(), size_of::<INPUT>() as i32) == count }
}

unsafe extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    remember(window);
}

/// Ignores this app, the desktop, the taskbar and the Start menu.
fn remember(window: HWND) {
    if !window.is_null() && !is_own(window) && !is_shell(window) {
        TARGET.set(window);
    }
}

/// Windows lists the top window first. Always-on-top windows are skipped
/// because they come first even when the user was working elsewhere.
unsafe extern "system" fn find_window(window: HWND, _: LPARAM) -> i32 {
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let skipped = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let mut hidden = 0u32;
        // Windows on other virtual desktops count as visible but cloaked.
        DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED as u32,
            &mut hidden as *mut _ as *mut _,
            size_of::<u32>() as u32,
        );
        if IsWindowVisible(window) != 0
            && IsIconic(window) == 0
            && style & skipped == 0
            && hidden == 0
            && GetWindowTextLengthW(window) > 0
        {
            remember(window);
        }
    }
    // Zero stops the search.
    TARGET.get().is_null() as i32
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    unsafe { GetWindowThreadProcessId(window, &mut process) };
    process
}

fn is_own(window: HWND) -> bool {
    process_of(window) == std::process::id()
}

fn is_shell(window: HWND) -> bool {
    let mut name = [0u16; 64];
    let length = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    let name = String::from_utf16_lossy(&name[..length.max(0) as usize]);
    matches!(
        name.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
            | "XamlExplorerHostIslandWindow"
            | "Windows.UI.Core.CoreWindow"
            | "ForegroundStaging"
            | "MultitaskingViewFrame"
    )
}

/// True if Windows would drop keystrokes this app sends to the window.
fn is_protected(window: HWND) -> bool {
    let own = integrity(std::process::id()).unwrap_or(0);
    // A process this app may not look at is treated as protected.
    integrity(process_of(window)).is_none_or(|level| level > own)
}

/// Windows' trust level of a process. Administrator programs have a higher one.
fn integrity(process: u32) -> Option<u32> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if process.is_null() {
            return None;
        }
        let mut token: HANDLE = null_mut();
        let opened = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        CloseHandle(process);
        if opened == 0 {
            return None;
        }
        // Room for the label and the short id it points to. u64 aligns it.
        let mut buffer = [0u64; 16];
        let mut length = 0;
        let read = GetTokenInformation(
            token,
            TokenIntegrityLevel,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        );
        CloseHandle(token);
        if read == 0 {
            return None;
        }
        let sid = (*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
        let count = *GetSidSubAuthorityCount(sid);
        Some(*GetSidSubAuthority(sid, count as u32 - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_level_is_read_for_own_process_and_refused_for_system() {
        assert!(integrity(std::process::id()).is_some());
        // Process 4 is Windows itself. It must never look safe to paste into.
        assert_eq!(integrity(4), None);
    }
}
