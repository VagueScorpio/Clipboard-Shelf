//! Keys that work in every program while the app is in the tray.
//!
//! They use RegisterHotKey, so Windows wakes the app only for these exact
//! combinations. The app never sees any other typing.

use crate::combo::{ALT, CTRL, Combo, SHIFT, WIN};
use crate::{app, tray};
use std::cell::RefCell;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Open,
    AddFromClipboard,
    New,
    Paste(u64),
}

const PROBE_ID: i32 = 0xBFFF;

struct State {
    /// The position in this list is the number Windows knows the keys by.
    wanted: Vec<(Combo, Action)>,
    /// How many of `wanted` may be registered right now.
    registered: usize,
    paused: bool,
    /// True while a key box waits for keys, so that pressing a current hotkey
    /// fills the box instead of running it.
    suspended: bool,
    /// Combinations that another program has. The user was told about them.
    taken: Vec<Combo>,
}

thread_local! {
    static STATE: RefCell<State> = const {
        RefCell::new(State {
            wanted: Vec::new(),
            registered: 0,
            paused: false,
            suspended: false,
            taken: Vec::new(),
        })
    };
}

/// Replaces all hotkeys.
pub fn set(wanted: Vec<(Combo, Action)>) {
    if STATE.with_borrow(|state| state.wanted != wanted) {
        update(|state| state.wanted = wanted);
    }
}

pub fn suspend(suspended: bool) {
    if STATE.with_borrow(|state| state.suspended != suspended) {
        update(|state| state.suspended = suspended);
    }
}

/// True if another program had the keys when this app asked for them.
pub fn is_taken(combo: Combo) -> bool {
    STATE.with_borrow(|state| state.taken.contains(&combo))
}

pub fn is_paused() -> bool {
    STATE.with_borrow(|state| state.paused)
}

pub fn toggle_pause() {
    update(|state| state.paused = !state.paused);
}

pub fn action(id: usize) -> Option<Action> {
    STATE.with_borrow(|state| state.wanted.get(id).map(|(_, action)| *action))
}

/// False if another program or Windows itself holds the keys. This app's own
/// hotkeys must be suspended.
pub fn is_available(combo: Combo) -> bool {
    let free = register(PROBE_ID, combo);
    if free {
        unsafe { UnregisterHotKey(app::host(), PROBE_ID) };
    }
    free
}

fn register(id: i32, combo: Combo) -> bool {
    let mut modifiers = MOD_NOREPEAT;
    for (bit, flag) in [
        (CTRL, MOD_CONTROL),
        (ALT, MOD_ALT),
        (SHIFT, MOD_SHIFT),
        (WIN, MOD_WIN),
    ] {
        if combo.modifiers & bit != 0 {
            modifiers |= flag;
        }
    }
    unsafe { RegisterHotKey(app::host(), id, modifiers, combo.key as u32) != 0 }
}

fn update(change: impl FnOnce(&mut State)) {
    let news = STATE.with_borrow_mut(|state| {
        for id in 0..state.registered {
            unsafe { UnregisterHotKey(app::host(), id as i32) };
        }
        state.registered = 0;
        change(state);
        if state.paused || state.suspended {
            return Vec::new();
        }
        state.registered = state.wanted.len();
        let taken: Vec<Combo> = (0..)
            .zip(&state.wanted)
            .filter(|(id, (combo, _))| !register(*id, *combo))
            .map(|(_, (combo, _))| *combo)
            .collect();
        let news = taken
            .iter()
            .filter(|combo| !state.taken.contains(combo))
            .map(Combo::to_string)
            .collect();
        state.taken = taken;
        news
    });
    // After the borrow, because showing a notification can run other messages.
    if !news.is_empty() {
        let text = format!(
            "Already used by another program, so not active here: {}. You can choose other keys.",
            news.join(", ")
        );
        tray::notify(app::host(), &text);
    }
}
