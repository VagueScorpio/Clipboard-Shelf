//! Reading and writing `snippets.json`.
//!
//! # File format
//!
//! ```json
//! { "format": 4, "settings": {}, "snippets": [ { "id": 1, "data": {} } ] }
//! ```
//!
//! Each entry keeps its `id` outside `data`, so that encryption can seal entries
//! one at a time. An encrypted file has a `vault` object and each entry has a
//! `sealed` text instead of `data`. See `vault.rs`. Settings and each snippet's
//! `hotkey` stay readable, because they are needed before unlocking.
//!
//! Format 1 (v1.2 and v1.3) had no settings or hotkeys. Format 2 (v1.4) had no
//! blanks and no keys for adding from the clipboard. Format 3 (v1.5) had no
//! encryption. All are still read, and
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
//!
//! Turning encryption on or off, or changing the password, uses `convert`. It
//! also replaces the backup, which would still have the old protection.

use crate::blanks;
use crate::combo::Combo;
use crate::settings::Settings;
use crate::snippet::Snippet;
use crate::vault::{Bytes, Vault};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FORMAT: u32 = 4;
pub const FILE: &str = "snippets.json";
pub const BACKUP: &str = "snippets.json.bak";
const TEMPORARY: &str = "snippets.json.tmp";
const BACKUP_TEMPORARY: &str = "snippets.json.bak.tmp";

/// The private part of an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Plain(Snippet),
    Sealed(Bytes),
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "EntryIn")]
pub struct Entry {
    pub id: u64,
    /// Pastes this snippet from any program.
    pub hotkey: Option<Combo>,
    pub data: Data,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryIn {
    id: u64,
    #[serde(default)]
    hotkey: Option<Combo>,
    data: Option<Snippet>,
    sealed: Option<Bytes>,
}

impl TryFrom<EntryIn> for Entry {
    type Error = &'static str;

    fn try_from(entry: EntryIn) -> Result<Entry, Self::Error> {
        let data = match (entry.data, entry.sealed) {
            (Some(snippet), None) => Data::Plain(snippet),
            (None, Some(bytes)) => Data::Sealed(bytes),
            _ => return Err("a snippet needs either data or sealed"),
        };
        Ok(Entry {
            id: entry.id,
            hotkey: entry.hotkey,
            data,
        })
    }
}

impl Serialize for Entry {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut entry = serializer.serialize_struct("Entry", 3)?;
        entry.serialize_field("id", &self.id)?;
        if let Some(hotkey) = &self.hotkey {
            entry.serialize_field("hotkey", hotkey)?;
        }
        match &self.data {
            Data::Plain(snippet) => entry.serialize_field("data", snippet)?,
            Data::Sealed(bytes) => entry.serialize_field("sealed", bytes)?,
        }
        entry.end()
    }
}

#[derive(Serialize)]
struct FileOut<'a> {
    format: u32,
    /// Exported files have none.
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<&'a Settings>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vault: Option<&'a Vault>,
    snippets: &'a [Entry],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileIn {
    format: u32,
    /// Exported files can have none.
    settings: Option<Settings>,
    vault: Option<Vault>,
    snippets: Vec<Entry>,
}

/// What an exported file holds.
pub struct Exported {
    pub contents: Contents,
    /// None: only the snippets were exported.
    pub settings: Option<Settings>,
}

/// Everything the file holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub settings: Settings,
    /// Some: every entry is sealed.
    pub vault: Option<Vault>,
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
    /// The change was made, but the backup still has the old protection.
    OldBackup(io::Error),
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
    parse_exported(bytes).map(|file| file.contents)
}

fn parse_exported(bytes: &[u8]) -> Result<Exported, LoadError> {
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
    let has_wrong_entry = file
        .snippets
        .iter()
        .any(|entry| file.vault.is_some() != matches!(entry.data, Data::Sealed(_)));
    if has_wrong_entry || file.vault.as_ref().is_some_and(|vault| !vault.is_valid()) {
        return Err(LoadError::Damaged(
            "the encryption details do not fit".into(),
        ));
    }
    let has_settings = file.settings.is_some();
    let mut contents = Contents {
        settings: file.settings.unwrap_or_default(),
        vault: file.vault,
        entries: file.snippets,
    };
    if file.format < 3 {
        upgrade(&mut contents);
    }
    Ok(Exported {
        settings: has_settings.then(|| contents.settings.clone()),
        contents,
    })
}

/// Fills in what files before format 3 did not have.
fn upgrade(contents: &mut Contents) {
    for entry in &mut contents.entries {
        // Text with braces was pasted as it is, so it must stay that way.
        if let Data::Plain(snippet) = &mut entry.data {
            snippet.has_blanks = !blanks::has_any(&snippet.text);
        }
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

fn read_bytes(path: &Path) -> Result<Vec<u8>, LoadError> {
    fs::read(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => LoadError::Missing,
        _ => LoadError::Unreadable(error),
    })
}

fn read(path: &Path) -> Result<(Contents, u64), LoadError> {
    let bytes = read_bytes(path)?;
    Ok((parse(&bytes)?, fingerprint(&bytes)))
}

/// Writes the snippets to a file that the user chose, with or without the
/// settings.
pub fn export(path: &Path, contents: &Contents, settings: Option<&Settings>) -> io::Result<()> {
    let bytes = write_with(contents, settings)?;
    // Beside the file, so that a failure leaves an older export as it was.
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}.tmp", std::process::id()));
    let temporary = Path::new(&temporary);
    let result = write_through(temporary, &bytes).and_then(|()| match import(temporary) {
        Ok(found)
            if found.contents.vault == contents.vault
                && found.contents.entries == contents.entries
                && found.settings.as_ref() == settings =>
        {
            replace(temporary, path)
        }
        _ => Err(io::Error::other("The file could not be read back.")),
    });
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

/// Reads an exported file, or a `snippets.json` from any version.
pub fn import(path: &Path) -> Result<Exported, LoadError> {
    parse_exported(&read_bytes(path)?)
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
        let current = self.current()?;
        let bytes = write(contents)?;
        let temporary = self.folder.join(TEMPORARY);
        write_through(&temporary, &bytes)?;
        if let Some(current) = current {
            self.back_up(&current)?;
        }
        replace(&temporary, &self.path())?;
        self.seen = Some(fingerprint(&bytes));
        Ok(())
    }

    /// Saves contents that have other protection than the file, and leaves no
    /// copy with the old protection behind.
    pub fn convert(&mut self, contents: &Contents) -> Result<(), SaveError> {
        self.convert_in_steps(contents, |_| Ok(()))
    }

    /// Tests use `reached` to stop where a crash could.
    fn convert_in_steps(
        &mut self,
        contents: &Contents,
        mut reached: impl FnMut(u32) -> io::Result<()>,
    ) -> Result<(), SaveError> {
        let current = self.current()?;
        let bytes = write(contents)?;
        let temporary = self.folder.join(TEMPORARY);
        if let Some(current) = current {
            self.back_up(&current)?;
        }
        reached(1)?;
        write_through(&temporary, &bytes)?;
        // The old file goes only if the new one can really be read back.
        if !matches!(read(&temporary), Ok((found, _)) if found == *contents) {
            let _ = fs::remove_file(&temporary);
            return Err(io::Error::other("The new file could not be read back.").into());
        }
        reached(2)?;
        replace(&temporary, &self.path())?;
        self.seen = Some(fingerprint(&bytes));
        reached(3)
            .and_then(|()| self.back_up(&bytes))
            .and_then(|()| reached(4))
            .map_err(SaveError::OldBackup)
    }

    /// Finishes a conversion to encryption or to a new password that a crash
    /// stopped. `vault` is the one in the current file.
    pub fn remove_old_protection(&self, vault: &Vault) -> io::Result<()> {
        for file in [TEMPORARY, BACKUP_TEMPORARY] {
            match fs::remove_file(self.folder.join(file)) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        let is_same = match self.read_backup() {
            Ok(backup) => backup.vault.as_ref() == Some(vault),
            Err(LoadError::Missing) => true,
            Err(LoadError::Unreadable(error)) => return Err(error),
            Err(_) => false,
        };
        if !is_same {
            self.back_up(&fs::read(self.path())?)?;
        }
        Ok(())
    }

    /// True for a file that the app itself writes.
    pub fn owns(&self, path: &Path) -> bool {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let folder = |path: &Path| fs::canonicalize(path).ok();
        name.to_lowercase().starts_with(FILE)
            && path.parent().and_then(folder) == folder(&self.folder)
    }

    /// Damaged files that were kept. They can hold readable snippets.
    pub fn kept_files(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        files
            .filter(|file| {
                let name = file.file_name().to_string_lossy().to_lowercase();
                name.starts_with("snippets.damaged-") && name.ends_with(".json")
            })
            .map(|file| file.path())
            .collect()
    }

    /// The bytes of the file, if nothing else changed it.
    fn current(&self) -> Result<Option<Vec<u8>>, SaveError> {
        let current = match fs::read(self.path()) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        if current.as_deref().map(fingerprint) != self.seen {
            return Err(SaveError::ChangedOutside);
        }
        Ok(current)
    }

    fn back_up(&self, bytes: &[u8]) -> io::Result<()> {
        let temporary = self.folder.join(BACKUP_TEMPORARY);
        write_through(&temporary, bytes)?;
        replace(&temporary, &self.folder.join(BACKUP))
    }
}

fn write(contents: &Contents) -> io::Result<Vec<u8>> {
    write_with(contents, Some(&contents.settings))
}

fn write_with(contents: &Contents, settings: Option<&Settings>) -> io::Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(&FileOut {
        format: FORMAT,
        settings,
        vault: contents.vault.as_ref(),
        snippets: &contents.entries,
    })?;
    bytes.push(b'\n');
    Ok(bytes)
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
            vault: None,
            entries: entries.to_vec(),
        }
    }

    pub fn entry(id: u64, text: &str) -> Entry {
        Entry {
            id,
            hotkey: None,
            data: Data::Plain(Snippet {
                title: format!("Title {id}"),
                text: text.into(),
                group: "Tests".into(),
                pinned: id.is_multiple_of(2),
                has_blanks: id.is_multiple_of(3),
            }),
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
        let has_blanks = contents.entries.iter().map(|entry| match &entry.data {
            Data::Plain(snippet) => snippet.has_blanks,
            Data::Sealed(_) => panic!(),
        });
        assert_eq!(has_blanks.collect::<Vec<_>>(), [true, false]);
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
    fn mixed_or_incomplete_encryption_is_damage() {
        let (vault, ..) = Vault::create("a").unwrap();
        let vault = serde_json::to_string(&vault).unwrap();
        let plain = r#""data":{"title":"","text":"","group":"","pinned":false}"#;
        let sealed = r#""sealed":"00""#;
        let file = |vault: &str, entry: &str| {
            parse(format!(r#"{{"format":4{vault},"snippets":[{{"id":1,{entry}}}]}}"#).as_bytes())
        };
        let vault = format!(r#","vault":{vault}"#);
        assert!(file(&vault, sealed).is_ok() && file("", plain).is_ok());
        let both = format!("{plain},{sealed}");
        for (vault, entry) in [
            ("", sealed),
            (&vault, plain),
            (&vault, &both),
            (&vault, r#""hotkey":null"#),
        ] {
            assert!(matches!(file(vault, entry), Err(LoadError::Damaged(_))));
        }
    }

    #[test]
    fn newer_format_is_refused() {
        let text = br#"{"format":5,"vault":{},"snippets":[{"id":1,"sealed":"x"}]}"#;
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

    #[test]
    fn a_crash_during_conversion_loses_nothing_and_is_cleaned_up() {
        for stop in 1..=4 {
            let folder = TestFolder::new();
            let mut store = Store::new(folder.0.clone());
            let plain = with(&[entry(1, "secret older")]);
            store.save(&plain).unwrap();
            let plain = with(&[entry(1, "secret newer")]);
            store.save(&plain).unwrap();
            let (vault, key, _) = Vault::create("p").unwrap();
            let Data::Plain(snippet) = &plain.entries[0].data else {
                panic!()
            };
            let mut sealed = plain.clone();
            let data = crate::vault::seal_snippet(&key, "snippet 1", snippet).unwrap();
            sealed.entries[0].data = Data::Sealed(data);
            sealed.vault = Some(vault.clone());
            let crash = |step| match step == stop {
                true => Err(io::Error::other("crash")),
                false => Ok(()),
            };
            assert!(store.convert_in_steps(&sealed, crash).is_err());

            let mut store = Store::new(folder.0.clone());
            let found = store.load().unwrap();
            assert_eq!(
                found,
                if stop < 3 {
                    plain.clone()
                } else {
                    sealed.clone()
                }
            );
            if stop < 3 {
                // Not converted yet. Trying again works.
                store.convert(&sealed).unwrap();
            }
            store.remove_old_protection(&vault).unwrap();
            for file in fs::read_dir(&folder.0).unwrap() {
                let text = fs::read_to_string(file.unwrap().path()).unwrap();
                assert!(!text.contains("secret"), "stopped at {stop}");
            }
            assert_eq!(store.load().unwrap(), sealed);
            assert_eq!(store.read_backup().unwrap(), sealed);
        }
    }
}
