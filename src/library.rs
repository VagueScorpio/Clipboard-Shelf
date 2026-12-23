//! The open snippet collection. Every change is saved at once. If saving
//! fails, the change is taken back so the screen always matches the file.

use crate::combo::Combo;
use crate::search::Query;
use crate::settings::Settings;
use crate::snippet::{Snippet, title_from};
use crate::storage::{Contents, Entry, SaveError, Store};

/// What became of text from the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Captured {
    New(u64),
    /// A snippet with exactly this text was there already.
    Exists(u64),
}

/// The group for text from the clipboard.
const INBOX: &str = "Inbox";

pub struct Library {
    store: Store,
    contents: Contents,
    /// Deleted snippets with the place they came from, newest last.
    deleted: Vec<(usize, Entry)>,
}

impl Library {
    pub fn new(store: Store, contents: Contents) -> Library {
        Library {
            store,
            contents,
            deleted: Vec::new(),
        }
    }

    pub fn get(&self, id: u64) -> Option<&Snippet> {
        self.contents
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| &entry.data)
    }

    pub fn hotkey(&self, id: u64) -> Option<Combo> {
        self.contents.entries[self.position(id)?].hotkey
    }

    pub fn settings(&self) -> &Settings {
        &self.contents.settings
    }

    pub fn contents(&self) -> &Contents {
        &self.contents
    }

    pub fn file(&self) -> std::path::PathBuf {
        self.store.path()
    }

    pub fn set_settings(&mut self, settings: Settings) -> Result<(), SaveError> {
        let old = std::mem::replace(&mut self.contents.settings, settings);
        if let Err(error) = self.store.save(&self.contents) {
            self.contents.settings = old;
            return Err(error);
        }
        Ok(())
    }

    /// The title of another snippet that uses these keys.
    pub fn snippet_using(&self, combo: Combo, except: Option<u64>) -> Option<&str> {
        self.contents
            .entries
            .iter()
            .find(|entry| entry.hotkey == Some(combo) && Some(entry.id) != except)
            .map(|entry| entry.data.title.as_str())
    }

    pub fn can_undo(&self) -> bool {
        !self.deleted.is_empty()
    }

    /// Ids of matching snippets in display order: title matches first, then
    /// pinned, then by title. With a group, only snippets in it.
    pub fn find(&self, query: &Query, group: Option<&str>) -> Vec<u64> {
        let mut found: Vec<_> = self
            .contents
            .entries
            .iter()
            .filter(|entry| group.is_none_or(|group| is_same_group(group, &entry.data.group)))
            .filter_map(|entry| {
                let data = &entry.data;
                let rank = query.check(data)?;
                Some((rank, !data.pinned, data.title.to_lowercase(), entry.id))
            })
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// Every group in use, by name. Letter case does not make a new group.
    pub fn groups(&self) -> Vec<String> {
        let entries = self.contents.entries.iter();
        let mut groups: Vec<_> = entries
            .map(|entry| &entry.data.group)
            .filter(|group| !group.is_empty())
            .map(|group| (group.to_lowercase(), group))
            .collect();
        groups.sort_unstable();
        groups.dedup_by(|a, b| a.0 == b.0);
        groups.into_iter().map(|(_, group)| group.clone()).collect()
    }

    /// Saves text from the clipboard, unless it is already here. Copied text
    /// often has braces that are not blanks, so none are asked for.
    pub fn capture(&mut self, text: String) -> Result<Captured, SaveError> {
        let same = self.contents.entries.iter().find(|e| e.data.text == text);
        if let Some(entry) = same {
            return Ok(Captured::Exists(entry.id));
        }
        let snippet = Snippet {
            title: title_from(&text),
            text,
            group: INBOX.into(),
            pinned: false,
            has_blanks: false,
        };
        self.add(snippet, None).map(Captured::New)
    }

    pub fn add(&mut self, snippet: Snippet, hotkey: Option<Combo>) -> Result<u64, SaveError> {
        // Counts deleted snippets too, so an undo cannot bring back a used id.
        let used = self
            .contents
            .entries
            .iter()
            .chain(self.deleted.iter().map(|(_, e)| e));
        let id = used.map(|entry| entry.id).max().map_or(1, |id| id + 1);
        self.contents.entries.push(Entry {
            id,
            hotkey,
            data: snippet,
        });
        self.store.save(&self.contents).inspect_err(|_| {
            self.contents.entries.pop();
        })?;
        Ok(id)
    }

    pub fn update(
        &mut self,
        id: u64,
        snippet: Snippet,
        hotkey: Option<Combo>,
    ) -> Result<(), SaveError> {
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        let entry = &mut self.contents.entries[at];
        let new = Entry {
            id,
            hotkey,
            data: snippet,
        };
        let old = std::mem::replace(entry, new);
        if let Err(error) = self.store.save(&self.contents) {
            self.contents.entries[at] = old;
            return Err(error);
        }
        Ok(())
    }

    /// Adds a copy without the hotkey and returns its id.
    pub fn duplicate(&mut self, id: u64) -> Result<Option<u64>, SaveError> {
        let Some(mut copy) = self.get(id).cloned() else {
            return Ok(None);
        };
        copy.title.push_str(" (copy)");
        self.add(copy, None).map(Some)
    }

    pub fn delete(&mut self, id: u64) -> Result<(), SaveError> {
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        let entry = self.contents.entries.remove(at);
        if let Err(error) = self.store.save(&self.contents) {
            self.contents.entries.insert(at, entry);
            return Err(error);
        }
        self.deleted.push((at, entry));
        Ok(())
    }

    /// Brings back the last deleted snippet and returns its id.
    pub fn undo_delete(&mut self) -> Result<Option<u64>, SaveError> {
        let Some((at, mut entry)) = self.deleted.pop() else {
            return Ok(None);
        };
        // The keys may have been given to something else since.
        if let Some(combo) = entry.hotkey
            && self.is_used(combo)
        {
            entry.hotkey = None;
        }
        let id = entry.id;
        let at = at.min(self.contents.entries.len());
        self.contents.entries.insert(at, entry);
        if let Err(error) = self.store.save(&self.contents) {
            self.deleted.push((at, self.contents.entries.remove(at)));
            return Err(error);
        }
        Ok(Some(id))
    }

    /// Switches the pin on or off.
    pub fn toggle_pin(&mut self, id: u64) -> Result<(), SaveError> {
        let Some(mut snippet) = self.get(id).cloned() else {
            return Ok(());
        };
        snippet.pinned = !snippet.pinned;
        let hotkey = self.hotkey(id);
        self.update(id, snippet, hotkey)
    }

    fn is_used(&self, combo: Combo) -> bool {
        let actions = self.settings().keys.list();
        actions.iter().any(|(_, keys)| *keys == Some(combo))
            || self.snippet_using(combo, None).is_some()
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.contents
            .entries
            .iter()
            .position(|entry| entry.id == id)
    }
}

pub fn is_same_group(a: &str, b: &str) -> bool {
    a == b || a.to_lowercase() == b.to_lowercase()
}

/// Snippets that have a hotkey.
pub fn hotkeys(contents: &Contents) -> Vec<(Combo, u64)> {
    let entries = contents.entries.iter();
    entries
        .filter_map(|entry| Some((entry.hotkey?, entry.id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::FILE;
    use crate::storage::tests::TestFolder;

    fn library(folder: &TestFolder) -> Library {
        Library::new(Store::new(folder.0.clone()), Contents::default())
    }

    fn snippet(title: &str, pinned: bool) -> Snippet {
        Snippet {
            title: title.into(),
            text: "sample".into(),
            group: String::new(),
            pinned,
            has_blanks: false,
        }
    }

    fn on_disk(folder: &TestFolder) -> Vec<Entry> {
        Store::new(folder.0.clone()).load().unwrap().entries
    }

    #[test]
    fn every_change_reaches_the_disk() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        let a = library.add(snippet("a", false), None).unwrap();
        let b = library.duplicate(a).unwrap().unwrap();
        assert_eq!(library.get(b).unwrap().title, "a (copy)");
        library.update(a, snippet("changed", true), None).unwrap();
        assert_eq!(on_disk(&folder), library.contents.entries);
        library.delete(a).unwrap();
        assert_eq!(on_disk(&folder), library.contents.entries);
        assert_eq!(library.contents.entries.len(), 1);
    }

    #[test]
    fn undo_restores_place_and_id_newest_first() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        for title in ["a", "b", "c"] {
            library.add(snippet(title, false), None).unwrap();
        }
        let before = library.contents.entries.clone();
        library.delete(1).unwrap();
        library.delete(3).unwrap();
        // The highest id is deleted, so this must not reuse it.
        assert_eq!(library.add(snippet("d", false), None).unwrap(), 4);
        library.delete(4).unwrap();
        assert_eq!(library.undo_delete().unwrap(), Some(4));
        library.delete(4).unwrap();
        library.deleted.pop();
        assert_eq!(library.undo_delete().unwrap(), Some(3));
        assert_eq!(library.undo_delete().unwrap(), Some(1));
        assert_eq!(library.undo_delete().unwrap(), None);
        assert_eq!(library.contents.entries, before);
        assert_eq!(on_disk(&folder), before);
    }

    #[test]
    fn hotkeys_stay_unique_through_copy_and_undo() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        let keys = Combo::try_from("Ctrl+Alt+1".to_owned()).unwrap();
        let a = library.add(snippet("a", false), Some(keys)).unwrap();
        let copy = library.duplicate(a).unwrap().unwrap();
        assert_eq!(library.hotkey(copy), None);
        library.toggle_pin(a).unwrap();
        assert_eq!(hotkeys(library.contents()), [(keys, a)]);
        assert!(library.get(a).unwrap().pinned);
        assert_eq!(library.snippet_using(keys, None), Some("a"));
        assert_eq!(library.snippet_using(keys, Some(a)), None);
        library.delete(a).unwrap();
        library.undo_delete().unwrap();
        assert_eq!(library.hotkey(a), Some(keys));
        library.delete(a).unwrap();
        library
            .update(copy, snippet("b", false), Some(keys))
            .unwrap();
        library.undo_delete().unwrap();
        assert_eq!(hotkeys(library.contents()), [(keys, copy)]);
    }

    #[test]
    fn failed_saves_take_the_change_back() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        library.add(snippet("a", false), None).unwrap();
        library.add(snippet("b", false), None).unwrap();
        library.delete(2).unwrap();
        let before = library.contents.entries.clone();
        folder.write(FILE, "changed by someone else");
        assert!(library.add(snippet("c", false), None).is_err());
        assert!(library.update(1, snippet("x", true), None).is_err());
        assert!(library.delete(1).is_err());
        assert!(library.undo_delete().is_err());
        assert_eq!(library.contents.entries, before);
        assert_eq!(library.deleted.len(), 1);
        assert_eq!(folder.read(FILE), "changed by someone else");
    }

    #[test]
    fn order_puts_pinned_first_then_title() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        for (title, pinned) in [
            ("beta", false),
            ("Alpha", false),
            ("Zulu", true),
            ("éa", false),
        ] {
            library.add(snippet(title, pinned), None).unwrap();
        }
        assert_eq!(library.find(&Query::new(""), None), [3, 2, 1, 4]);
        assert_eq!(library.find(&Query::new("a"), None), [2, 1, 4, 3]);
    }

    #[test]
    fn captured_text_goes_to_the_inbox_once() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        let text = "\r\n  First {name} line \r\nsecond\r\n";
        assert_eq!(library.capture(text.into()).unwrap(), Captured::New(1));
        let saved = library.get(1).unwrap();
        assert_eq!(saved.title, "First {name} line");
        assert_eq!((saved.text.as_str(), saved.group.as_str()), (text, "Inbox"));
        assert!(!saved.has_blanks && !saved.pinned);
        assert_eq!(library.capture(text.into()).unwrap(), Captured::Exists(1));
        assert_eq!(on_disk(&folder).len(), 1);
        // Only an exact match counts.
        assert_eq!(
            library.capture(text.trim().into()).unwrap(),
            Captured::New(2)
        );
    }

    #[test]
    fn groups_ignore_letter_case_and_filter_the_list() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        for (title, group) in [("a", "work"), ("b", ""), ("c", "Email"), ("d", "Work")] {
            let mut snippet = snippet(title, false);
            snippet.group = group.into();
            library.add(snippet, None).unwrap();
        }
        assert_eq!(library.groups(), ["Email", "Work"]);
        assert_eq!(library.find(&Query::new(""), Some("WORK")), [1, 4]);
        assert_eq!(library.find(&Query::new("d"), Some("work")), [4]);
        assert_eq!(library.find(&Query::new(""), Some("gone")), [0; 0]);
    }
}
