//! What the user can choose in Settings. Stored in `snippets.json`.

use crate::combo::*;
use serde::{Deserialize, Serialize};

/// None means the user cleared the keys.
pub type Keys = Option<Combo>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub stay_in_tray: bool,
    /// In tray mode, only copy the chosen snippet instead of pasting it.
    pub copy_only: bool,
    /// After a paste, put back the text that was on the clipboard before.
    pub restore_clipboard: bool,
    /// With encryption, lock after this many minutes without use. 0: never.
    pub lock_minutes: u32,
    pub keys: ActionKeys,
}

/// One day.
pub const MOST_LOCK_MINUTES: u32 = 1440;

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            stay_in_tray: false,
            copy_only: false,
            restore_clipboard: false,
            lock_minutes: 10,
            keys: ActionKeys::default(),
        }
    }
}

/// The first three work in every program while the app is in the tray. The
/// others work while the panel is open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ActionKeys {
    pub open: Keys,
    pub add: Keys,
    pub new: Keys,
    pub edit: Keys,
    pub delete: Keys,
    pub pin: Keys,
    pub copy: Keys,
}

impl Default for ActionKeys {
    fn default() -> ActionKeys {
        let keys = |modifiers, letter: u8| Some(Combo::new(modifiers, letter as u16));
        ActionKeys {
            open: keys(CTRL | ALT, b' '),
            add: keys(CTRL | ALT, b'A'),
            new: keys(CTRL | ALT, b'N'),
            edit: keys(CTRL, b'E'),
            delete: keys(CTRL, b'D'),
            pin: keys(CTRL, b'P'),
            copy: keys(CTRL | SHIFT, b'C'),
        }
    }
}

impl ActionKeys {
    /// Every action in the order Settings shows them.
    pub fn list(&self) -> [(&'static str, Keys); 7] {
        [
            ("Open panel", self.open),
            ("Add from clipboard", self.add),
            ("New snippet", self.new),
            ("Edit", self.edit),
            ("Delete", self.delete),
            ("Pin or unpin", self.pin),
            ("Copy only", self.copy),
        ]
    }

    pub fn from_list([open, add, new, edit, delete, pin, copy]: [Keys; 7]) -> ActionKeys {
        ActionKeys {
            open,
            add,
            new,
            edit,
            delete,
            pin,
            copy,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_unique() {
        let list = ActionKeys::default().list();
        for (at, (name, keys)) in list.iter().enumerate() {
            assert_eq!(keys.unwrap().problem(), None, "{name}");
            assert!(list[..at].iter().all(|(_, other)| other != keys), "{name}");
        }
        let values = list.map(|(_, keys)| keys);
        assert_eq!(ActionKeys::from_list(values), ActionKeys::default());
    }

    #[test]
    fn missing_keys_get_defaults_and_cleared_keys_stay_cleared() {
        let settings: Settings =
            serde_json::from_str(r#"{"stay_in_tray":true,"keys":{"open":null}}"#).unwrap();
        assert!(settings.stay_in_tray);
        assert_eq!(settings.keys.open, None);
        assert_eq!(settings.keys.new, ActionKeys::default().new);
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
    }
}
