//! The open snippet collection. Every change is saved at once. If saving
//! fails, the change is taken back so the screen always matches the file.

use crate::combo::Combo;
use crate::search::Query;
use crate::settings::{ActionKeys, Settings};
use crate::snippet::{Snippet, title_from};
use crate::storage::{Contents, Data, Entry, SaveError, Store};
use crate::vault::{Key, Vault, open_snippet, seal_snippet};
use crate::win::lower;
use std::borrow::Cow;
use std::io;
use std::rc::Rc;
use zeroize::{Zeroize, Zeroizing};

/// What became of text from the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Captured {
    New(u64),
    /// A snippet with exactly this text was there already.
    Exists(u64),
}

/// A snippet that is not in the library, and the hotkey it had.
pub type Loose = (Snippet, Option<Combo>);

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    /// Hotkeys that were left out.
    pub lost_keys: usize,
}

/// How an exported file is protected.
pub enum Protection {
    None,
    /// As the library is now, with its password and recovery key.
    Same,
    New(Vault, Rc<Key>),
}

/// The group for text from the clipboard.
const INBOX: &str = "Inbox";

pub struct Library {
    store: Store,
    contents: Contents,
    /// Set while encryption is on.
    key: Option<Rc<Key>>,
    /// Deleted snippets with the place they came from, newest last.
    deleted: Vec<(usize, Entry)>,
}

/// Ties a sealed entry to its place in the file.
fn purpose(id: u64) -> String {
    format!("snippet {id}")
}

fn protect(key: Option<&Key>, id: u64, snippet: Snippet) -> io::Result<Data> {
    Ok(match key {
        Some(key) => Data::Sealed(seal_snippet(key, &purpose(id), &snippet)?),
        None => Data::Plain(snippet),
    })
}

impl Library {
    /// `key` opens the entries of an encrypted file.
    pub fn new(store: Store, contents: Contents, key: Option<Rc<Key>>) -> Library {
        Library {
            store,
            contents,
            key,
            deleted: Vec::new(),
        }
    }

    /// Opens one snippet. It is wiped from memory when dropped.
    pub fn get(&self, id: u64) -> Option<Snippet> {
        let entry = &self.contents.entries[self.position(id)?];
        self.read(entry).map(Cow::into_owned)
    }

    /// None if an encrypted entry was changed by something else.
    fn read<'a>(&self, entry: &'a Entry) -> Option<Cow<'a, Snippet>> {
        match (&entry.data, &self.key) {
            (Data::Plain(snippet), _) => Some(Cow::Borrowed(snippet)),
            (Data::Sealed(sealed), Some(key)) => {
                open_snippet(key, &purpose(entry.id), sealed).map(Cow::Owned)
            }
            (Data::Sealed(_), None) => None,
        }
    }

    fn all(&self) -> impl Iterator<Item = (&Entry, Cow<'_, Snippet>)> {
        let entries = self.contents.entries.iter();
        entries.filter_map(|entry| Some((entry, self.read(entry)?)))
    }

    /// False if an encrypted entry cannot be opened.
    pub fn is_intact(&self) -> bool {
        match &self.key {
            Some(key) => opens_all(&self.contents, key),
            None => true,
        }
    }

    /// Set while encryption is on.
    pub fn vault(&self) -> Option<&Vault> {
        self.contents.vault.as_ref()
    }

    pub fn into_store(self) -> Store {
        self.store
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Turns encryption on.
    pub fn encrypt(&mut self, vault: Vault, key: Rc<Key>) -> Result<(), SaveError> {
        self.protect(Some(vault), Some(key))
    }

    /// Turns encryption off.
    pub fn decrypt(&mut self) -> Result<(), SaveError> {
        self.protect(None, None)
    }

    /// Changes the password. The entries stay as they are.
    pub fn set_vault(&mut self, vault: Vault) -> Result<(), SaveError> {
        let mut contents = self.contents.clone();
        contents.vault = Some(vault);
        let result = self.store.convert(&contents);
        if let Ok(()) | Err(SaveError::OldBackup(_)) = result {
            self.contents = contents;
        }
        result
    }

    fn protect(&mut self, vault: Option<Vault>, key: Option<Rc<Key>>) -> Result<(), SaveError> {
        let contents = Contents {
            settings: self.contents.settings.clone(),
            entries: self.reseal(key.as_deref())?,
            vault,
        };
        let deleted = self.deleted.iter();
        let deleted = deleted
            .map(|(at, entry)| Ok((*at, self.reseal_one(entry, key.as_deref())?)))
            .collect::<io::Result<_>>()?;
        let result = self.store.convert(&contents);
        if let Ok(()) | Err(SaveError::OldBackup(_)) = result {
            self.contents = contents;
            self.deleted = deleted;
            self.key = key;
        }
        result
    }

    /// Every entry with another protection. No key: plain.
    fn reseal(&self, key: Option<&Key>) -> io::Result<Vec<Entry>> {
        let entries = self.contents.entries.iter();
        entries.map(|entry| self.reseal_one(entry, key)).collect()
    }

    fn reseal_one(&self, entry: &Entry, key: Option<&Key>) -> io::Result<Entry> {
        let unreadable = || io::Error::other("A snippet could not be decrypted.");
        let snippet = self.read(entry).ok_or_else(unreadable)?;
        let data = protect(key, entry.id, snippet.clone().into_owned())?;
        // Proof that nothing is lost, before the old file goes.
        if let (Data::Sealed(sealed), Some(key)) = (&data, key)
            && open_snippet(key, &purpose(entry.id), sealed).as_ref() != Some(&*snippet)
        {
            return Err(unreadable());
        }
        Ok(Entry {
            id: entry.id,
            hotkey: entry.hotkey,
            data,
        })
    }

    pub fn count(&self) -> usize {
        self.contents.entries.len()
    }

    /// The snippets for an exported file, without the settings.
    pub fn for_export(&self, protection: Protection) -> io::Result<Contents> {
        let (vault, entries) = match protection {
            Protection::Same => (self.contents.vault.clone(), self.contents.entries.clone()),
            Protection::New(vault, key) => (Some(vault), self.reseal(Some(&key))?),
            Protection::None => (None, self.reseal(None)?),
        };
        Ok(Contents {
            settings: Settings::default(),
            vault,
            entries,
        })
    }

    /// Leaves out snippets that are here already, and repeats in the list. Same
    /// means the same title, text and group.
    pub fn only_new(&self, found: Vec<Loose>) -> Vec<Loose> {
        let is_same =
            |a: &Snippet, b: &Snippet| a.text == b.text && a.title == b.title && a.group == b.group;
        let here: Vec<_> = self.all().map(|(_, data)| data).collect();
        let mut new: Vec<Loose> = Vec::with_capacity(found.len());
        for (mut snippet, hotkey) in found {
            // Only a file that was edited by hand can lack titles.
            if snippet.title.trim().is_empty() {
                snippet.title = title_from(&snippet.text);
            }
            if snippet.title.is_empty() {
                snippet.title = "Untitled".into();
            }
            let is_here = here.iter().any(|other| is_same(other, &snippet))
                || new.iter().any(|(other, _)| is_same(other, &snippet));
            if !is_here {
                new.push((snippet, hotkey));
            }
        }
        new
    }

    /// Adds snippets from another file in one save. A hotkey stays only if its
    /// keys are free here and `is_taken` agrees. `settings` replace the ones here,
    /// but keys that a snippet here has stay with that snippet.
    pub fn import(
        &mut self,
        found: Vec<Loose>,
        settings: Option<Settings>,
        is_taken: impl Fn(Combo) -> bool,
    ) -> Result<Imported, SaveError> {
        let before = self.contents.entries.len();
        let mut id = self.next_id();
        let mut result = Imported::default();
        let old_settings = self.contents.settings.clone();
        if let Some(mut settings) = settings {
            settings.keys = ActionKeys::from_list(settings.keys.list().map(|(_, wanted)| {
                let keys = wanted.filter(|combo| self.snippet_using(*combo, None).is_none());
                result.lost_keys += (keys != wanted) as usize;
                keys
            }));
            self.contents.settings = settings;
        }
        let add = || -> Result<(), SaveError> {
            for (snippet, wanted) in found {
                let hotkey = wanted.filter(|combo| !is_taken(*combo) && !self.is_used(*combo));
                result.lost_keys += (hotkey != wanted) as usize;
                let data = protect(self.key.as_deref(), id, snippet)?;
                self.contents.entries.push(Entry { id, hotkey, data });
                result.added += 1;
                id += 1;
            }
            self.store.save(&self.contents)
        };
        if let Err(error) = add() {
            self.contents.settings = old_settings;
            self.contents.entries.truncate(before);
            return Err(error);
        }
        Ok(result)
    }

    /// Counts deleted snippets too, so an undo cannot bring back a used id.
    fn next_id(&self) -> u64 {
        let deleted = self.deleted.iter().map(|(_, entry)| entry);
        let used = self.contents.entries.iter().chain(deleted);
        used.map(|entry| entry.id).max().map_or(1, |id| id + 1)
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
    pub fn snippet_using(&self, combo: Combo, except: Option<u64>) -> Option<String> {
        let mut entries = self.contents.entries.iter();
        let entry = entries.find(|e| e.hotkey == Some(combo) && Some(e.id) != except)?;
        Some(self.read(entry)?.title.clone())
    }

    pub fn can_undo(&self) -> bool {
        !self.deleted.is_empty()
    }

    /// Ids of matching snippets in display order: title matches first, then
    /// pinned, then by title. With a group, only snippets in it.
    pub fn find(&self, query: &Query, group: Option<&str>) -> Vec<u64> {
        let mut found: Vec<_> = self
            .all()
            .filter(|(_, data)| group.is_none_or(|group| is_same_group(group, &data.group)))
            .filter_map(|(entry, data)| {
                let rank = query.check(&data)?;
                Some((rank, !data.pinned, lower(&data.title), entry.id))
            })
            .collect();
        found.sort_unstable_by(|a, b| (a.0, a.1, &*a.2, a.3).cmp(&(b.0, b.1, &*b.2, b.3)));
        found.into_iter().map(|(.., id)| id).collect()
    }

    /// Every group in use, by name. Letter case does not make a new group.
    pub fn groups(&self) -> Vec<String> {
        let mut groups: Vec<_> = self
            .all()
            .filter(|(_, data)| !data.group.is_empty())
            .map(|(_, data)| (lower(&data.group), data.group.clone()))
            .collect();
        groups.sort_unstable_by(|a, b| (&*a.0, &a.1).cmp(&(&*b.0, &b.1)));
        groups.dedup_by(|a, b| {
            let is_same = a.0 == b.0;
            if is_same {
                a.1.zeroize();
            }
            is_same
        });
        groups.into_iter().map(|(_, group)| group).collect()
    }

    /// Saves text from the clipboard, unless it is already here. Copied text
    /// often has braces that are not blanks, so none are asked for.
    pub fn capture(&mut self, text: String) -> Result<Captured, SaveError> {
        let mut text = Zeroizing::new(text);
        let same = self.all().find(|(_, data)| data.text == *text);
        if let Some(id) = same.map(|(entry, _)| entry.id) {
            return Ok(Captured::Exists(id));
        }
        let snippet = Snippet {
            title: title_from(&text),
            text: std::mem::take(&mut *text),
            group: INBOX.into(),
            pinned: false,
            has_blanks: false,
        };
        self.add(snippet, None).map(Captured::New)
    }

    pub fn add(&mut self, snippet: Snippet, hotkey: Option<Combo>) -> Result<u64, SaveError> {
        let id = self.next_id();
        let data = protect(self.key.as_deref(), id, snippet)?;
        self.contents.entries.push(Entry { id, hotkey, data });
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
        let data = protect(self.key.as_deref(), id, snippet)?;
        let new = Entry { id, hotkey, data };
        let old = std::mem::replace(&mut self.contents.entries[at], new);
        if let Err(error) = self.store.save(&self.contents) {
            self.contents.entries[at] = old;
            return Err(error);
        }
        Ok(())
    }

    /// Adds a copy without the hotkey and returns its id.
    pub fn duplicate(&mut self, id: u64) -> Result<Option<u64>, SaveError> {
        let Some(mut copy) = self.get(id) else {
            return Ok(None);
        };
        // Growing the title would leave a copy of it in memory.
        let title = [&*copy.title, " (copy)"].concat();
        std::mem::replace(&mut copy.title, title).zeroize();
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
        let Some(mut snippet) = self.get(id) else {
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
    a == b || lower(a) == lower(b)
}

/// True if the key opens every entry of an encrypted file.
pub fn opens_all(contents: &Contents, key: &Key) -> bool {
    contents.entries.iter().all(|entry| match &entry.data {
        Data::Plain(_) => true,
        Data::Sealed(sealed) => open_snippet(key, &purpose(entry.id), sealed).is_some(),
    })
}

/// Opens every entry of a file. None: one of them cannot be opened.
pub fn open_all(contents: Contents, key: Option<&Key>) -> Option<Vec<Loose>> {
    let entries = contents.entries.into_iter();
    entries
        .map(|entry| {
            let snippet = match entry.data {
                Data::Plain(snippet) => snippet,
                Data::Sealed(sealed) => open_snippet(key?, &purpose(entry.id), &sealed)?,
            };
            Some((snippet, entry.hotkey))
        })
        .collect()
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
        Library::new(Store::new(folder.0.clone()), Contents::default(), None)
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
    fn export_and_import_with_each_protection() {
        let (from, to) = (TestFolder::new(), TestFolder::new());
        let mut library = library(&from);
        let keys = |text: &str| Some(Combo::try_from(text.to_owned()).unwrap());
        let mut first = snippet("secret one", true);
        first.text = "secret 漢字\r\n{name}".into();
        first.has_blanks = true;
        library.add(first.clone(), keys("Ctrl+Alt+1")).unwrap();
        library.add(snippet("secret two", false), None).unwrap();
        let expected = vec![
            (first, keys("Ctrl+Alt+1")),
            (snippet("secret two", false), None),
        ];

        let path = to.0.join("export.json");
        let (vault, key, _) = Vault::create("for the file").unwrap();
        for protection in [Protection::None, Protection::New(vault, Rc::new(key))] {
            let is_plain = matches!(protection, Protection::None);
            let contents = library.for_export(protection).unwrap();
            crate::storage::export(&path, &contents, None).unwrap();
            let text = to.read("export.json");
            assert_eq!(text.contains("secret"), is_plain);
            assert!(!text.contains("settings"));
            let file = crate::storage::import(&path).unwrap();
            assert!(file.settings.is_none());
            let read = file.contents;
            let key = read.vault.as_ref();
            let key = key.map(|vault| vault.open("for the file").unwrap().unwrap());
            assert_eq!(open_all(read, key.as_ref()), Some(expected.clone()));
        }

        // With encryption on, the file opens with the library's own password.
        let (vault, key, _) = Vault::create("mine").unwrap();
        library.encrypt(vault, Rc::new(key)).unwrap();
        let contents = library.for_export(Protection::Same).unwrap();
        crate::storage::export(&path, &contents, Some(library.settings())).unwrap();
        assert!(!to.read("export.json").contains("secret"));
        let file = crate::storage::import(&path).unwrap();
        assert_eq!(file.settings.as_ref(), Some(library.settings()));
        let read = file.contents;
        assert!(open_all(read.clone(), None).is_none());
        let key = read.vault.as_ref().unwrap().open("mine").unwrap().unwrap();
        assert_eq!(open_all(read, Some(&key)), Some(expected));
        // Nothing else is left beside the exported file.
        assert_eq!(std::fs::read_dir(&to.0).unwrap().count(), 1);
        assert!(library.store().owns(&from.0.join("SNIPPETS.json.bak")));
        assert!(!library.store().owns(&path));
        assert!(!library.store().owns(&to.0.join(FILE)));
    }

    #[test]
    fn import_adds_only_what_is_new_and_all_or_nothing() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        let keys = |text: &str| Some(Combo::try_from(text.to_owned()).unwrap());
        library
            .add(snippet("a", false), keys("Ctrl+Alt+1"))
            .unwrap();
        let mut untitled = snippet("", false);
        untitled.text = "First line\nSecond".into();
        let found = vec![
            (snippet("a", true), keys("Ctrl+Alt+9")),
            (snippet("b", true), keys("Ctrl+Alt+1")),
            (snippet("c", false), keys("Ctrl+Alt+2")),
            (snippet("c", false), None),
            (snippet("d", false), keys("Ctrl+Alt+2")),
            (snippet("e", false), keys("Ctrl+Alt+3")),
            (untitled, None),
        ];
        let new = library.only_new(found);
        assert_eq!(new.len(), 5);

        let before = library.contents.clone();
        let other = Settings {
            copy_only: true,
            ..Settings::default()
        };
        folder.write(FILE, "changed by something else");
        assert!(library.import(new.clone(), Some(other), |_| false).is_err());
        assert_eq!(library.contents, before);

        let bytes = serde_json::to_string(&serde_json::json!({
            "format": 4, "snippets": before.entries
        }));
        folder.write(FILE, &bytes.unwrap());
        let mut library = Library::new(Store::new(folder.0.clone()), Contents::default(), None);
        library.contents = library.store.load().unwrap();
        let result = library.import(new, None, |combo| Some(combo) == keys("Ctrl+Alt+3"));
        let expected = Imported {
            added: 5,
            lost_keys: 3,
        };
        assert_eq!(result.unwrap(), expected);
        assert_eq!(on_disk(&folder), library.contents.entries);
        let titles = library
            .all()
            .map(|(entry, data)| (data.title.clone(), entry.hotkey));
        let title = |title: &str, hotkey| (title.to_owned(), hotkey);
        assert_eq!(
            titles.collect::<Vec<_>>(),
            [
                title("a", keys("Ctrl+Alt+1")),
                title("b", None),
                title("c", keys("Ctrl+Alt+2")),
                title("d", None),
                title("e", None),
                title("First line", None),
            ]
        );
    }

    #[test]
    fn imported_settings_come_first_but_never_take_a_snippets_keys() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        let keys = |text: &str| Some(Combo::try_from(text.to_owned()).unwrap());
        library
            .add(snippet("mine", false), keys("Ctrl+Alt+1"))
            .unwrap();
        let mut settings = Settings {
            lock_minutes: 3,
            ..Settings::default()
        };
        settings.keys.open = keys("Ctrl+Alt+1");
        settings.keys.new = keys("Ctrl+Alt+2");
        let found = vec![
            // Free in the file, because its settings use other keys for this.
            (snippet("a", false), Settings::default().keys.new),
            (snippet("b", false), keys("Ctrl+Alt+2")),
        ];
        let result = library.import(found, Some(settings.clone()), |_| false);
        let expected = Imported {
            added: 2,
            lost_keys: 2,
        };
        assert_eq!(result.unwrap(), expected);
        settings.keys.open = None;
        assert_eq!(library.settings(), &settings);
        let ids = [
            (keys("Ctrl+Alt+1").unwrap(), 1),
            (Settings::default().keys.new.unwrap(), 2),
        ];
        assert_eq!(hotkeys(library.contents()), ids);
        let saved = Store::new(folder.0.clone()).load().unwrap();
        assert_eq!(&saved, library.contents());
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
        assert_eq!(library.snippet_using(keys, None).as_deref(), Some("a"));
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

    /// Every byte the app left in the folder.
    fn everything(folder: &TestFolder) -> String {
        let files = std::fs::read_dir(&folder.0).unwrap();
        files
            .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
            .collect()
    }

    fn reopen(folder: &TestFolder, password: Option<&str>) -> Library {
        let mut store = Store::new(folder.0.clone());
        let contents = store.load().unwrap();
        let key = contents.vault.as_ref().map(|vault| {
            let key = vault.open(password.unwrap()).unwrap();
            Rc::new(key.expect("wrong password"))
        });
        Library::new(store, contents, key)
    }

    #[test]
    fn encryption_leaves_nothing_readable_and_loses_nothing() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        for title in ["one", "two", "three"] {
            let mut snippet = snippet(&format!("secret title {title}"), title == "two");
            snippet.text = format!("secret text {title} 漢字\r\n");
            snippet.group = "secret group".into();
            library.add(snippet, None).unwrap();
        }
        library.delete(3).unwrap();
        let before: Vec<_> = (1..=2).map(|id| library.get(id)).collect();
        assert!(everything(&folder).contains("secret"));
        let (vault, key, _) = Vault::create("password").unwrap();
        library.encrypt(vault, Rc::new(key)).unwrap();
        assert!(!everything(&folder).contains("secret"));
        // Later changes stay encrypted too, in the file and in the backup.
        library.undo_delete().unwrap();
        let mut changed = library.get(1).unwrap();
        changed.text.push_str("secret more");
        library.update(1, changed.clone(), None).unwrap();
        assert_eq!(
            library.capture("secret copy".into()).unwrap(),
            Captured::New(4)
        );
        assert_eq!(
            library.capture("secret copy".into()).unwrap(),
            Captured::Exists(4)
        );
        assert_eq!(library.groups(), ["Inbox", "secret group"]);
        assert_eq!(library.find(&Query::new("three"), None), [3]);
        assert!(!everything(&folder).contains("secret"));
        let mut library = reopen(&folder, Some("password"));
        assert!(library.is_intact());
        assert_eq!(library.get(1), Some(changed));
        assert_eq!(library.get(2), before[1]);
        library.decrypt().unwrap();
        assert!(!everything(&folder).contains("vault"));
        assert_eq!(reopen(&folder, None).get(2), before[1]);
    }

    #[test]
    fn a_new_password_leaves_no_file_that_the_old_one_opens() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        library.add(snippet("a", false), None).unwrap();
        let (vault, key, _) = Vault::create("old").unwrap();
        library.encrypt(vault.clone(), Rc::new(key)).unwrap();
        let key = vault.open("old").unwrap().unwrap();
        library
            .set_vault(vault.with_password("new", &key).unwrap())
            .unwrap();
        for file in std::fs::read_dir(&folder.0).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            folder.write(FILE, &text);
            let vault = Store::new(folder.0.clone()).load().unwrap().vault.unwrap();
            assert!(vault.open("old").unwrap().is_none());
        }
        assert!(reopen(&folder, Some("new")).get(1).is_some());
    }

    #[test]
    fn swapped_entries_are_noticed() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        library.add(snippet("a", false), None).unwrap();
        library.add(snippet("b", false), None).unwrap();
        let (vault, key, _) = Vault::create("p").unwrap();
        library.encrypt(vault, Rc::new(key)).unwrap();
        let entries = &mut library.contents.entries;
        let first = entries[0].data.clone();
        entries[0].data = std::mem::replace(&mut entries[1].data, first);
        assert!(!library.is_intact());
        assert_eq!(library.get(1), None);
    }

    #[test]
    fn failed_conversion_changes_nothing() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        library.add(snippet("a", false), None).unwrap();
        folder.write(FILE, "changed by someone else");
        let (vault, key, _) = Vault::create("p").unwrap();
        assert!(library.encrypt(vault, Rc::new(key)).is_err());
        assert!(library.vault().is_none() && library.get(1).is_some());
        assert_eq!(folder.read(FILE), "changed by someone else");
    }
}
