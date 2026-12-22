//! Loads the snippets and asks the user what to do when that fails.

use crate::folder;
use crate::library::Library;
use crate::storage::{BACKUP, Entry, FILE, LoadError, SaveError, Store};
use crate::win::{ask, show_error};
use std::mem::zeroed;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{HWND, SYSTEMTIME};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Returns None if the user cancels or nothing safe can be done.
pub fn open_library() -> Option<Library> {
    let mut store = Store::new(folder::find()?);
    match store.load() {
        Ok(entries) => Some(Library::new(store, entries)),
        Err(LoadError::Missing) => match store.read_backup() {
            Ok(entries) => recover(store, "snippets.json is missing.", entries),
            Err(_) => Some(Library::new(store, Vec::new())),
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
                Ok(entries) => recover(store, &problem, entries),
                Err(_) => start_empty(store, &problem),
            }
        }
    }
}

fn recover(mut store: Store, problem: &str, entries: Vec<Entry>) -> Option<Library> {
    let count = match entries.len() {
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
    if let Err(error) = store.save(&entries) {
        report_save_error(null_mut(), &error);
        return None;
    }
    Some(Library::new(store, entries))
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
    Some(Library::new(store, Vec::new()))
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
    };
    show_error(owner, &text);
}
