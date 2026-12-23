//! Reading and writing `snippets.json`.
//!
//! # File format
//!
//! ```json
//! { "format": 3, "settings": {}, "snippets": [ { "id": 1, "data": {} } ] }
//! ```
//!
//! Each entry keeps its `id` outside `data` so that encryption (phase 6) can
//! seal entries one at a time. An encrypted file will use a higher `format`,
//! add a `vault` object (Argon2id settings plus the data key wrapped by the
//! password and by the recovery key) and replace each `data` object with a
//! `sealed` string. Settings and each snippet's `hotkey` stay readable, because they
//! are needed before unlocking.
//!
//! Format 1 (v1.2 and v1.3) had no settings or hotkeys. Format 2 (v1.4) had no
//! blanks and no keys for adding from the clipboard. Both are still read, and
//! `upgrade` keeps their snippets and keys working as before.
//!
//! Any change to the format raises the number. This version refuses files with
//! a higher number instead of dropping what it does not understand.
//!
//! # Saving
//!
//! The new content goes to a temporary file, the current file is copied to the
//! backup, then the temporary file replaces the current one. A crash at any
//! point leaves a complete current file.

use crate::blanks;
use crate::combo::Combo;
use crate::settings::Settings;
use crate::snippet::Snippet;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FORMAT: u32 = 3;
pub const FILE: &str = "snippets.json";
pub const BACKUP: &str = "snippets.json.bak";
const TEMPORARY: &str = "snippets.json.tmp";
const BACKUP_TEMPORARY: &str = "snippets.json.bak.tmp";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: u64,
    /// Pastes this snippet from any program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hotkey: Option<Combo>,
    pub data: Snippet,
}

#[derive(Serialize)]
struct FileOut<'a> {
    format: u32,
    settings: &'a Settings,
    snippets: &'a [Entry],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileIn {
    format: u32,
    #[serde(default)]
    settings: Settings,
    snippets: Vec<Entry>,
}

/// Everything the file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub settings: Settings,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct FormatOnly {
    format: u32,
}

/// Why a file could not be used. The file itself is left alone.
#[derive(Debug)]
pub enum LoadError {
    Missing,
    /// Made by a newer version of the app.
    Newer,
    Damaged(String),
    /// Windows could not read it, for example because it is locked.
    Unreadable(io::Error),
}

#[derive(Debug)]
pub enum SaveError {
    /// Another program changed the file since it was loaded.
    ChangedOutside,
    Io(io::Error),
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        SaveError::Io(error)
    }
}

/// The folder that holds the snippet file, and what was last seen in it.
#[derive(Debug)]
pub struct Store {
    folder: PathBuf,
    /// Fingerprint of the file as last loaded or saved. None: no file.
    seen: Option<u64>,
}

fn fingerprint(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

fn parse(bytes: &[u8]) -> Result<Contents, LoadError> {
    let damaged = |error: serde_json::Error| LoadError::Damaged(error.to_string());
    // Notepad may add a byte order mark.
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let version: FormatOnly = serde_json::from_slice(bytes).map_err(damaged)?;
    if version.format > FORMAT {
        return Err(LoadError::Newer);
    }
    let file: FileIn = serde_json::from_slice(bytes).map_err(damaged)?;
    let mut ids: Vec<u64> = file.snippets.iter().map(|entry| entry.id).collect();
    ids.sort_unstable();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(LoadError::Damaged("two snippets share one id".into()));
    }
    let mut contents = Contents {
        settings: file.settings,
        entries: file.snippets,
    };
    if file.format < 3 {
        upgrade(&mut contents);
    }
    Ok(contents)
}

/// Fills in what files before format 3 did not have.
fn upgrade(contents: &mut Contents) {
    for entry in &mut contents.entries {
        // Text with braces was pasted as it is, so it must stay that way.
        entry.data.has_blanks = !blanks::has_any(&entry.data.text);
    }
    // The new default keys may already belong to something else.
    let add = contents.settings.keys.add.take();
    let actions = contents.settings.keys.list();
    let is_used = actions.iter().any(|(_, keys)| *keys == add)
        || contents.entries.iter().any(|entry| entry.hotkey == add);
    if !is_used {
        contents.settings.keys.add = add;
    }
}

fn read(path: &Path) -> Result<(Contents, u64), LoadError> {
    let bytes = fs::read(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => LoadError::Missing,
        _ => LoadError::Unreadable(error),
    })?;
    Ok((parse(&bytes)?, fingerprint(&bytes)))
}

fn write_through(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Replaces `to` in one step. Virus scanners can hold a new file for a moment.
fn replace(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 0;
    loop {
        match fs::rename(from, to) {
            Err(_) if tries < 5 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(40));
            }
            result => return result,
        }
    }
}

/// True if files can be created in the folder.
pub fn is_writable(folder: &Path) -> bool {
    let probe = folder.join("snippets.probe.tmp");
    let created = File::create(&probe).is_ok();
    created && fs::remove_file(&probe).is_ok()
}

impl Store {
    pub fn new(folder: PathBuf) -> Store {
        Store { folder, seen: None }
    }

    pub fn path(&self) -> PathBuf {
        self.folder.join(FILE)
    }

    pub fn load(&mut self) -> Result<Contents, LoadError> {
        self.seen = None;
        let (contents, seen) = read(&self.path())?;
        self.seen = Some(seen);
        Ok(contents)
    }

    /// Reads the backup without changing anything.
    pub fn read_backup(&self) -> Result<Contents, LoadError> {
        read(&self.folder.join(BACKUP)).map(|(contents, _)| contents)
    }

    /// Renames a file out of the way, so that nothing overwrites it.
    pub fn set_aside(&mut self, file: &str, stamp: &str) -> io::Result<PathBuf> {
        for attempt in 1.. {
            let suffix = if attempt == 1 {
                String::new()
            } else {
                format!("-{attempt}")
            };
            let target = self
                .folder
                .join(format!("snippets.damaged-{stamp}{suffix}.json"));
            if target.try_exists()? {
                continue;
            }
            fs::rename(self.folder.join(file), &target)?;
            if file == FILE {
                self.seen = None;
            }
            return Ok(target);
        }
        unreachable!()
    }

    pub fn save(&mut self, contents: &Contents) -> Result<(), SaveError> {
        let current = match fs::read(self.path()) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if current.as_deref().map(fingerprint) != self.seen {
            return Err(SaveError::ChangedOutside);
        }

        let mut bytes = serde_json::to_vec_pretty(&FileOut {
            format: FORMAT,
            settings: &contents.settings,
            snippets: &contents.entries,
        })
        .map_err(io::Error::from)?;
        bytes.push(b'\n');

        let temporary = self.folder.join(TEMPORARY);
        write_through(&temporary, &bytes)?;
        if let Some(current) = current {
            let backup_temporary = self.folder.join(BACKUP_TEMPORARY);
            write_through(&backup_temporary, &current)?;
            replace(&backup_temporary, &self.folder.join(BACKUP))?;
        }
        replace(&temporary, &self.path())?;
        self.seen = Some(fingerprint(&bytes));
        Ok(())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A folder that is removed when the test ends.
    pub struct TestFolder(pub PathBuf);

    impl TestFolder {
        pub fn new() -> TestFolder {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!(
                "shelf-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            TestFolder(folder)
        }

        pub fn write(&self, file: &str, text: &str) {
            fs::write(self.0.join(file), text).unwrap();
        }

        pub fn read(&self, file: &str) -> String {
            fs::read_to_string(self.0.join(file)).unwrap()
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn with(entries: &[Entry]) -> Contents {
        Contents {
            settings: Settings::default(),
            entries: entries.to_vec(),
        }
    }

    pub fn entry(id: u64, text: &str) -> Entry {
        Entry {
            id,
            hotkey: None,
            data: Snippet {
                title: format!("Title {id}"),
                text: text.into(),
                group: "Tests".into(),
                pinned: id.is_multiple_of(2),
                has_blanks: id.is_multiple_of(3),
            },
        }
    }

    #[test]
    fn text_survives_exactly() {
        let folder = TestFolder::new();
        let texts = [
            "line 1\r\nline 2\nline 3\rend",
            "  spaces\ttabs  \n\n",
            "héllo 😀 漢字 عربى e\u{301} \u{200d}",
            "quotes \" \\ \u{0} \u{1f} {name}",
            "",
        ];
        let entries: Vec<Entry> = (1..).zip(texts).map(|(id, text)| entry(id, text)).collect();
        Store::new(folder.0.clone()).save(&with(&entries)).unwrap();
        assert_eq!(Store::new(folder.0.clone()).load().unwrap(), with(&entries));
    }

    #[test]
    fn missing_file_is_not_an_error_to_report() {
        let folder = TestFolder::new();
        let mut store = Store::new(folder.0.clone());
        assert!(matches!(store.load(), Err(LoadError::Missing)));
        store.save(&with(&[entry(1, "a")])).unwrap();
        assert!(!folder.0.join(BACKUP).exists());
    }

    #[test]
    fn backup_holds_the_previous_save() {
        let folder = TestFolder::new();
        let mut store = Store::new(folder.0.clone());
        store.save(&with(&[entry(1, "first")])).unwrap();
        store.save(&with(&[entry(1, "second")])).unwrap();
        store.save(&with(&[entry(1, "third")])).unwrap();
        assert_eq!(store.read_backup().unwrap(), with(&[entry(1, "second")]));
        assert_eq!(store.load().unwrap(), with(&[entry(1, "third")]));
        let mut left: Vec<_> = fs::read_dir(&folder.0)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(left, [FILE, BACKUP]);
    }

    #[test]
    fn damaged_files_are_reported_and_never_overwritten() {
        let good = r#"{"format":1,"snippets":[{"id":1,"data":{"title":"","text":"","group":"","pinned":false}}]}"#;
        assert!(parse(good.as_bytes()).is_ok());
        for bad in [
            "",
            "not json",
            &good[..good.len() - 2],
            r#"{"snippets":[]}"#,
            r#"{"format":1}"#,
            r#"{"format":1,"snippets":[],"extra":1}"#,
            r#"{"format":1,"snippets":[{"id":1}]}"#,
            &good.replace("}]}", "},{\"id\":1,\"data\":{\"title\":\"\",\"text\":\"\",\"group\":\"\",\"pinned\":false}}]}"),
        ] {
            let folder = TestFolder::new();
            folder.write(FILE, bad);
            let mut store = Store::new(folder.0.clone());
            assert!(matches!(store.load(), Err(LoadError::Damaged(_))), "{bad}");
            assert!(matches!(
                store.save(&with(&[entry(1, "new")])),
                Err(SaveError::ChangedOutside)
            ));
            assert_eq!(folder.read(FILE), bad);
        }
    }

    #[test]
    fn settings_and_hotkeys_survive_and_old_files_get_defaults() {
        let folder = TestFolder::new();
        let mut contents = with(&[entry(1, "a")]);
        contents.settings.stay_in_tray = true;
        contents.settings.keys.open = None;
        contents.entries[0].hotkey = Combo::try_from("Ctrl+Alt+1".to_owned()).ok();
        let mut store = Store::new(folder.0.clone());
        store.save(&contents).unwrap();
        assert_eq!(store.load().unwrap(), contents);
        assert!(contents.entries[0].hotkey.is_some());
        let old = parse(br#"{"format":1,"snippets":[]}"#).unwrap();
        assert_eq!(old, Contents::default());
    }

    #[test]
    fn upgrading_keeps_old_snippets_and_keys_working() {
        let old = |settings: &str, hotkey: &str| {
            let entry = |id, more: &str, text: &str| {
                format!(
                    r#"{{"id":{id}{more},"data":{{"title":"","text":"{text}","group":"","pinned":false}}}}"#
                )
            };
            let snippets = [entry(1, hotkey, "plain"), entry(2, "", "Hi {name}")].join(",");
            parse(
                format!(r#"{{"format":2,"settings":{settings},"snippets":[{snippets}]}}"#)
                    .as_bytes(),
            )
            .unwrap()
        };
        let contents = old("{}", "");
        assert!(contents.entries[0].data.has_blanks);
        assert!(!contents.entries[1].data.has_blanks);
        let add = Settings::default().keys.add;
        assert!(add.is_some());
        assert_eq!(contents.settings.keys.add, add);
        for (settings, hotkey) in [
            ("{}", r#","hotkey":"Ctrl+Alt+A""#),
            (r#"{"keys":{"edit":"Ctrl+Alt+A"}}"#, ""),
        ] {
            assert_eq!(old(settings, hotkey).settings.keys.add, None);
        }
    }

    #[test]
    fn newer_format_is_refused() {
        let text = br#"{"format":4,"vault":{},"snippets":[{"id":1,"sealed":"x"}]}"#;
        assert!(matches!(parse(text), Err(LoadError::Newer)));
    }

    #[test]
    fn byte_order_mark_is_accepted() {
        assert!(parse(b"\xEF\xBB\xBF{\"format\":1,\"snippets\":[]}").is_ok());
    }

    #[test]
    fn outside_changes_block_saving() {
        let folder = TestFolder::new();
        let mut store = Store::new(folder.0.clone());
        store.save(&with(&[entry(1, "mine")])).unwrap();
        let mut other = Store::new(folder.0.clone());
        other.load().unwrap();
        other.save(&with(&[entry(1, "theirs")])).unwrap();
        assert!(matches!(
            store.save(&with(&[entry(1, "mine again")])),
            Err(SaveError::ChangedOutside)
        ));
        fs::remove_file(folder.0.join(FILE)).unwrap();
        assert!(matches!(
            store.save(&with(&[entry(1, "mine again")])),
            Err(SaveError::ChangedOutside)
        ));
    }

    #[test]
    fn set_aside_keeps_every_damaged_copy() {
        let folder = TestFolder::new();
        let mut store = Store::new(folder.0.clone());
        for text in ["bad 1", "bad 2"] {
            folder.write(FILE, text);
            store.set_aside(FILE, "20260102-030405").unwrap();
        }
        assert_eq!(
            folder.read("snippets.damaged-20260102-030405.json"),
            "bad 1"
        );
        assert_eq!(
            folder.read("snippets.damaged-20260102-030405-2.json"),
            "bad 2"
        );
        store.save(&with(&[entry(1, "fresh")])).unwrap();
    }

    #[test]
    fn interrupted_save_leaves_the_old_file() {
        let folder = TestFolder::new();
        let mut store = Store::new(folder.0.clone());
        store.save(&with(&[entry(1, "safe")])).unwrap();
        // A crash can leave half-written temporary files behind.
        folder.write(TEMPORARY, "{\"format\":1,\"snip");
        folder.write(BACKUP_TEMPORARY, "{");
        assert_eq!(store.load().unwrap(), with(&[entry(1, "safe")]));
        store.save(&with(&[entry(1, "after")])).unwrap();
        assert_eq!(store.load().unwrap(), with(&[entry(1, "after")]));
    }

    #[test]
    fn failed_save_leaves_the_old_file() {
        let folder = TestFolder::new();
        let mut store = Store::new(folder.0.clone());
        store.save(&with(&[entry(1, "safe")])).unwrap();
        // A folder in the way makes the temporary file impossible to create.
        fs::create_dir(folder.0.join(TEMPORARY)).unwrap();
        assert!(matches!(
            store.save(&with(&[entry(1, "lost")])),
            Err(SaveError::Io(_))
        ));
        assert_eq!(store.load().unwrap(), with(&[entry(1, "safe")]));
    }

    #[test]
    fn writable_check_leaves_nothing_behind() {
        let folder = TestFolder::new();
        assert!(is_writable(&folder.0));
        assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 0);
        assert!(!is_writable(&folder.0.join("missing")));
    }
}
