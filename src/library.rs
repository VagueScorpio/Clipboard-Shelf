//! The open snippet collection. Every change is saved at once. If saving
//! fails, the change is taken back so the screen always matches the file.

use crate::search::Query;
use crate::snippet::Snippet;
use crate::storage::{Entry, SaveError, Store};

pub struct Library {
    store: Store,
    entries: Vec<Entry>,
    /// Deleted snippets with the place they came from, newest last.
    deleted: Vec<(usize, Entry)>,
}

impl Library {
    pub fn new(store: Store, entries: Vec<Entry>) -> Library {
        Library {
            store,
            entries,
            deleted: Vec::new(),
        }
    }

    pub fn get(&self, id: u64) -> Option<&Snippet> {
        self.entries
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| &entry.data)
    }

    pub fn can_undo(&self) -> bool {
        !self.deleted.is_empty()
    }

    /// Ids of matching snippets in display order: title matches first, then
    /// pinned, then by title.
    pub fn find(&self, query: &Query) -> Vec<u64> {
        let mut found: Vec<_> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let data = &entry.data;
                let rank = query.check(data)?;
                Some((rank, !data.pinned, data.title.to_lowercase(), entry.id))
            })
            .collect();
        found.sort_unstable();
        found.into_iter().map(|(.., id)| id).collect()
    }

    pub fn add(&mut self, snippet: Snippet) -> Result<u64, SaveError> {
        // Counts deleted snippets too, so an undo cannot bring back a used id.
        let used = self
            .entries
            .iter()
            .chain(self.deleted.iter().map(|(_, e)| e));
        let id = used.map(|entry| entry.id).max().map_or(1, |id| id + 1);
        self.entries.push(Entry { id, data: snippet });
        self.store.save(&self.entries).inspect_err(|_| {
            self.entries.pop();
        })?;
        Ok(id)
    }

    pub fn update(&mut self, id: u64, snippet: Snippet) -> Result<(), SaveError> {
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        let old = std::mem::replace(&mut self.entries[at].data, snippet);
        if let Err(error) = self.store.save(&self.entries) {
            self.entries[at].data = old;
            return Err(error);
        }
        Ok(())
    }

    /// Adds a copy and returns its id.
    pub fn duplicate(&mut self, id: u64) -> Result<Option<u64>, SaveError> {
        let Some(mut copy) = self.get(id).cloned() else {
            return Ok(None);
        };
        copy.title.push_str(" (copy)");
        self.add(copy).map(Some)
    }

    pub fn delete(&mut self, id: u64) -> Result<(), SaveError> {
        let Some(at) = self.position(id) else {
            return Ok(());
        };
        let entry = self.entries.remove(at);
        if let Err(error) = self.store.save(&self.entries) {
            self.entries.insert(at, entry);
            return Err(error);
        }
        self.deleted.push((at, entry));
        Ok(())
    }

    /// Brings back the last deleted snippet and returns its id.
    pub fn undo_delete(&mut self) -> Result<Option<u64>, SaveError> {
        let Some((at, entry)) = self.deleted.pop() else {
            return Ok(None);
        };
        let id = entry.id;
        let at = at.min(self.entries.len());
        self.entries.insert(at, entry);
        if let Err(error) = self.store.save(&self.entries) {
            self.deleted.push((at, self.entries.remove(at)));
            return Err(error);
        }
        Ok(Some(id))
    }

    fn position(&self, id: u64) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::FILE;
    use crate::storage::tests::TestFolder;

    fn library(folder: &TestFolder) -> Library {
        Library::new(Store::new(folder.0.clone()), Vec::new())
    }

    fn snippet(title: &str, pinned: bool) -> Snippet {
        Snippet {
            title: title.into(),
            text: "sample".into(),
            group: String::new(),
            pinned,
        }
    }

    fn on_disk(folder: &TestFolder) -> Vec<Entry> {
        Store::new(folder.0.clone()).load().unwrap()
    }

    #[test]
    fn every_change_reaches_the_disk() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        let a = library.add(snippet("a", false)).unwrap();
        let b = library.duplicate(a).unwrap().unwrap();
        assert_eq!(library.get(b).unwrap().title, "a (copy)");
        library.update(a, snippet("changed", true)).unwrap();
        assert_eq!(on_disk(&folder), library.entries);
        library.delete(a).unwrap();
        assert_eq!(on_disk(&folder), library.entries);
        assert_eq!(library.entries.len(), 1);
    }

    #[test]
    fn undo_restores_place_and_id_newest_first() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        for title in ["a", "b", "c"] {
            library.add(snippet(title, false)).unwrap();
        }
        let before = library.entries.clone();
        library.delete(1).unwrap();
        library.delete(3).unwrap();
        // The highest id is deleted, so this must not reuse it.
        assert_eq!(library.add(snippet("d", false)).unwrap(), 4);
        library.delete(4).unwrap();
        assert_eq!(library.undo_delete().unwrap(), Some(4));
        library.delete(4).unwrap();
        library.deleted.pop();
        assert_eq!(library.undo_delete().unwrap(), Some(3));
        assert_eq!(library.undo_delete().unwrap(), Some(1));
        assert_eq!(library.undo_delete().unwrap(), None);
        assert_eq!(library.entries, before);
        assert_eq!(on_disk(&folder), before);
    }

    #[test]
    fn failed_saves_take_the_change_back() {
        let folder = TestFolder::new();
        let mut library = library(&folder);
        library.add(snippet("a", false)).unwrap();
        library.add(snippet("b", false)).unwrap();
        library.delete(2).unwrap();
        let before = library.entries.clone();
        folder.write(FILE, "changed by someone else");
        assert!(library.add(snippet("c", false)).is_err());
        assert!(library.update(1, snippet("x", true)).is_err());
        assert!(library.delete(1).is_err());
        assert!(library.undo_delete().is_err());
        assert_eq!(library.entries, before);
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
            library.add(snippet(title, pinned)).unwrap();
        }
        assert_eq!(library.find(&Query::new("")), [3, 2, 1, 4]);
        assert_eq!(library.find(&Query::new("a")), [2, 1, 4, 3]);
    }
}
