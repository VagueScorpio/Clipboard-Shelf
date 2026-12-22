//! A key combination such as Ctrl+Alt+Space.

use serde::{Deserialize, Serialize};
use std::fmt;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;

const MODIFIERS: [(u8, &str); 4] = [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")];

const NAMED: [(u16, &str); 22] = [
    (VK_SPACE, "Space"),
    (VK_RETURN, "Enter"),
    (VK_TAB, "Tab"),
    (VK_BACK, "Backspace"),
    (VK_ESCAPE, "Esc"),
    (VK_INSERT, "Insert"),
    (VK_DELETE, "Delete"),
    (VK_HOME, "Home"),
    (VK_END, "End"),
    (VK_PRIOR, "PageUp"),
    (VK_NEXT, "PageDown"),
    (VK_LEFT, "Left"),
    (VK_RIGHT, "Right"),
    (VK_UP, "Up"),
    (VK_DOWN, "Down"),
    (VK_ADD, "NumPlus"),
    (VK_SUBTRACT, "NumMinus"),
    (VK_MULTIPLY, "NumStar"),
    (VK_DIVIDE, "NumSlash"),
    (VK_DECIMAL, "NumPoint"),
    (VK_PAUSE, "Pause"),
    (VK_SNAPSHOT, "PrintScreen"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Combo {
    pub modifiers: u8,
    /// Windows virtual key code.
    pub key: u16,
}

impl Combo {
    pub const fn new(modifiers: u8, key: u16) -> Combo {
        Combo { modifiers, key }
    }

    /// Why this combination must not be used, or None if it is fine.
    pub fn problem(self) -> Option<String> {
        // Shift alone would take capital letters away from every program.
        if self.modifiers & (CTRL | ALT | WIN) == 0 {
            return Some("Hold Ctrl, Alt or the Windows key together with another key.".into());
        }
        let reserved = match (self.modifiers, self.key) {
            (CTRL, key) => b"ACSVXYZ".contains(&(key as u8)) && key < 0x100 || key == VK_ESCAPE,
            (ALT, key) => matches!(key, VK_TAB | VK_ESCAPE | VK_SPACE | VK_F4),
            (modifiers, VK_ESCAPE) => modifiers == CTRL | SHIFT,
            (modifiers, VK_TAB) => modifiers & ALT != 0,
            (modifiers, VK_DELETE) => modifiers == CTRL | ALT,
            (WIN, key) => key == b'L' as u16,
            _ => false,
        };
        reserved.then(|| format!("{self} is reserved for Windows and other programs."))
    }
}

/// The combination held right now, given the key that was just pressed.
pub fn pressed(key: u16) -> Combo {
    let held = |key: u16| unsafe { GetKeyState(key as i32) } < 0;
    let mut modifiers = 0;
    for (bit, is_held) in [
        (CTRL, held(VK_CONTROL)),
        (ALT, held(VK_MENU)),
        (SHIFT, held(VK_SHIFT)),
        (WIN, held(VK_LWIN) || held(VK_RWIN)),
    ] {
        if is_held {
            modifiers |= bit;
        }
    }
    Combo { modifiers, key }
}

/// Modifier keys on their own, and keys made by other software, do not finish a
/// combination.
pub fn is_ignored(key: u16) -> bool {
    matches!(
        key,
        VK_SHIFT
            | VK_CONTROL
            | VK_MENU
            | VK_LWIN
            | VK_RWIN
            | VK_LSHIFT
            | VK_RSHIFT
            | VK_LCONTROL
            | VK_RCONTROL
            | VK_LMENU
            | VK_RMENU
            | VK_CAPITAL
            | VK_NUMLOCK
            | VK_SCROLL
            | VK_PACKET
            | VK_PROCESSKEY
    )
}

impl fmt::Display for Combo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (bit, name) in MODIFIERS {
            if self.modifiers & bit != 0 {
                write!(f, "{name}+")?;
            }
        }
        if let Some((_, name)) = NAMED.iter().find(|(key, _)| *key == self.key) {
            return f.write_str(name);
        }
        match self.key {
            key @ (0x30..=0x39 | 0x41..=0x5A) => write!(f, "{}", key as u8 as char),
            key @ VK_F1..=VK_F24 => write!(f, "F{}", key - VK_F1 + 1),
            key @ VK_NUMPAD0..=VK_NUMPAD9 => write!(f, "Num{}", key - VK_NUMPAD0),
            // Punctuation keys differ by keyboard, so the file keeps the code.
            key => write!(f, "Key{key}"),
        }
    }
}

impl From<Combo> for String {
    fn from(combo: Combo) -> String {
        combo.to_string()
    }
}

impl TryFrom<String> for Combo {
    type Error = String;

    fn try_from(text: String) -> Result<Combo, String> {
        let unknown = || format!("unknown key combination \"{text}\"");
        let mut rest = text.as_str();
        let mut modifiers = 0;
        for (bit, name) in MODIFIERS {
            if let Some(after) = rest.strip_prefix(name).and_then(|r| r.strip_prefix('+')) {
                modifiers |= bit;
                rest = after;
            }
        }
        let number = |prefix: &str| rest.strip_prefix(prefix)?.parse::<u16>().ok();
        let key = if let Some((key, _)) = NAMED.iter().find(|(_, name)| *name == rest) {
            *key
        } else if let [letter @ (b'0'..=b'9' | b'A'..=b'Z')] = rest.as_bytes() {
            *letter as u16
        } else if let Some(n @ 1..=24) = number("F") {
            VK_F1 + n - 1
        } else if let Some(n @ 0..=9) = number("Num") {
            VK_NUMPAD0 + n
        } else if let Some(n @ 1..=254) = number("Key") {
            n
        } else {
            return Err(unknown());
        };
        Ok(Combo { modifiers, key })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_survives_text_and_back() {
        for key in 1..=254 {
            for modifiers in 0..16 {
                let combo = Combo::new(modifiers, key);
                assert_eq!(Combo::try_from(combo.to_string()), Ok(combo));
            }
        }
    }

    #[test]
    fn text_is_readable() {
        let show = |modifiers, key| Combo::new(modifiers, key).to_string();
        assert_eq!(show(CTRL | ALT, VK_SPACE), "Ctrl+Alt+Space");
        assert_eq!(show(CTRL | SHIFT | WIN, b'A' as u16), "Ctrl+Shift+Win+A");
        assert_eq!(show(ALT, VK_F12), "Alt+F12");
        for bad in [
            "",
            "Ctrl+",
            "Ctrl+Foo",
            "a",
            "F25",
            "Num10",
            "Key0",
            "Alt+Ctrl+A",
        ] {
            assert!(Combo::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }

    #[test]
    fn unsafe_combinations_are_refused() {
        let refused = |modifiers, key| Combo::new(modifiers, key).problem().is_some();
        assert!(refused(0, b'A' as u16));
        assert!(refused(SHIFT, b'A' as u16));
        assert!(refused(CTRL, b'V' as u16));
        assert!(refused(ALT, VK_F4));
        assert!(refused(ALT | SHIFT, VK_TAB));
        assert!(!refused(CTRL | ALT, VK_SPACE));
        assert!(!refused(CTRL | SHIFT, b'V' as u16));
        assert!(!refused(CTRL, b'E' as u16));
        assert!(!refused(CTRL, VK_RETURN));
    }
}
