//! Loads the snippets and asks the user what to do when that fails.

use crate::library::{self, Library};
use crate::storage::{BACKUP, Contents, FILE, LoadError, SaveError, Store};
use crate::vault::Key;
use crate::win::{ask, show_error};
use crate::{app, encryption, folder, lock};
use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, SYSTEMTIME};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Reads the file without asking or changing anything. None: it needs the user.
pub fn peek() -> Option<Contents> {
    let mut store = Store::new(folder::find_quietly()?);
    match store.load() {
        Ok(contents) => Some(contents),
        // A new shelf, unless a backup shows that a file was lost.
        Err(LoadError::Missing) if store.read_backup().is_err() => Some(Contents::default()),
        Err(_) => None,
    }
}

/// Returns None if the user cancels or nothing safe can be done.
pub fn open_library() -> Option<Library> {
    let mut store = Store::new(folder::find()?);
    match store.load() {
        Ok(contents) => unlock(store, contents),
        Err(LoadError::Missing) => match store.read_backup() {
            Ok(contents) => recover(store, "snippets.json is missing.", contents),
            Err(_) => unlock(store, Contents::default()),
        },
        Err(LoadError::Newer) => {
            show_error(
                null_mut(),
                &format!(
                    "These snippets were saved by a newer version of Clipboard Shelf. \
                     Use that version to open them. Nothing was changed.\n\n{}",
                    store.path().display()
                ),
            );
            None
        }
        Err(LoadError::Unreadable(error)) => {
            show_error(
                null_mut(),
                &format!(
                    "Windows could not read your snippets. Nothing was changed.\n\n{}\n{error}",
                    store.path().display()
                ),
            );
            None
        }
        Err(LoadError::Damaged(reason)) => {
            let problem = format!("snippets.json is damaged and can't be read.\n({reason})");
            match store.read_backup() {
                Ok(contents) => recover(store, &problem, contents),
                Err(_) => start_empty(store, &problem),
            }
        }
    }
}

/// The last step of opening. Asks for the password if the file is encrypted.
fn unlock(store: Store, contents: Contents) -> Option<Library> {
    // Settings and hotkeys work before the password is known.
    app::contents_loaded(&contents);
    let Some(vault) = contents.vault.clone() else {
        return Some(Library::new(store, contents, None));
    };
    let (key, by_recovery) = encryption::unlock(&vault)?;
    let minutes = contents.settings.lock_minutes;
    lock::unlock(vault.clone(), key.clone(), minutes);
    let mut library = Library::new(store, contents, Some(key.clone()));
    if !library.is_intact() {
        let problem = "Some encrypted snippets were changed or damaged and can't be read.";
        let store = library.into_store();
        let recovered = match store.read_backup() {
            Ok(backup) if is_readable(&backup, &key) => recover(store, problem, backup),
            _ => {
                show_error(
                    null_mut(),
                    &format!(
                        "{problem} There is no usable backup. Nothing was changed.\n\n{}",
                        store.path().display()
                    ),
                );
                None
            }
        };
        if recovered.is_none() {
            lock::forget();
        }
        return recovered;
    }
    if let Err(error) = library.store().remove_old_protection(&vault) {
        report_save_error(null_mut(), &SaveError::OldBackup(error));
    }
    if by_recovery {
        encryption::choose_password_after_recovery(&mut library);
    }
    Some(library)
}

/// True if the key opens every entry, so that restoring it helps.
fn is_readable(contents: &Contents, key: &Key) -> bool {
    contents.vault.is_some() && library::opens_all(contents, key)
}

fn recover(mut store: Store, problem: &str, contents: Contents) -> Option<Library> {
    let count = match contents.entries.len() {
        1 => "1 snippet".to_owned(),
        count => format!("{count} snippets"),
    };
    let question = format!(
        "{problem}\n\nThe backup has {count}. It may miss your latest change.\n\n\
         Yes: use the backup. A damaged file is kept under a new name.\n\
         No: change nothing and close.\n\n{}",
        store.path().display()
    );
    if ask(null_mut(), &question, MB_YESNO | MB_ICONWARNING) != IDYES {
        return None;
    }
    if store.path().exists() && !set_aside(&mut store) {
        return None;
    }
    if let Err(error) = store.save(&contents) {
        report_save_error(null_mut(), &error);
        return None;
    }
    unlock(store, contents)
}

fn start_empty(mut store: Store, problem: &str) -> Option<Library> {
    let question = format!(
        "{problem}\n\nThere is no usable backup ({BACKUP}).\n\n\
         OK: start with an empty shelf. The damaged file is kept under a new name.\n\
         Cancel: change nothing and close.\n\n{}",
        store.path().display()
    );
    if ask(
        null_mut(),
        &question,
        MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
    ) != IDOK
        || !set_aside(&mut store)
    {
        return None;
    }
    unlock(store, Contents::default())
}

fn set_aside(store: &mut Store) -> bool {
    match store.set_aside(FILE, &time_stamp()) {
        Ok(_) => true,
        Err(error) => {
            show_error(
                null_mut(),
                &format!("The damaged file couldn't be renamed. Nothing was changed.\n\n{error}"),
            );
            false
        }
    }
}

fn time_stamp() -> String {
    let mut now: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut now) };
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}

pub fn report_save_error(owner: HWND, error: &SaveError) {
    let text = match error {
        SaveError::ChangedOutside => {
            "Another program changed or removed snippets.json, so this change was not saved.\n\n\
             Copy any text you want to keep, then close and reopen Clipboard Shelf."
                .to_owned()
        }
        SaveError::Io(error) => format!("This change could not be saved.\n\n{error}"),
        SaveError::OldBackup(error) => format!(
            "Your change was made, but the old backup ({BACKUP}) could not be replaced. It still \
             has the old protection. Close programs that may use it, then delete it yourself, or \
             open Clipboard Shelf again to retry.\n\n{error}"
        ),
    };
    show_error(owner, &text);
}
