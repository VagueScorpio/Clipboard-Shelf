//! Exporting snippets to a file and importing them from one.
//!
//! An export has the format of `snippets.json` without the settings.

use crate::encryption::{self, Purpose};
use crate::library::{self, Imported, Loose, Protection};
use crate::storage::{self, LoadError};
use crate::win::{ask, show_error};
use crate::{files, lock, panel, settings_window};
use std::mem::zeroed;
use std::path::Path;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn count(number: usize) -> String {
    match number {
        1 => "1 snippet".to_owned(),
        number => format!("{number} snippets"),
    }
}

pub fn export(owner: HWND) {
    let state = panel::with_library(|library| (library.count(), library.vault().is_some()));
    let Some((number, is_encrypted)) = state else {
        return;
    };
    if number == 0 {
        ask(
            owner,
            "There are no snippets to export.",
            MB_OK | MB_ICONINFORMATION,
        );
        return;
    }
    let how = if is_encrypted {
        "It opens with the password and the recovery key that you use now, \
         also if you change the password here later."
    } else {
        "You choose a password for the file."
    };
    let question = format!(
        "Export {}. Do you want to encrypt the file?\n\n\
         Yes: only someone with the password can read it. {how}\n\n\
         No: anyone who can open the file can read it.",
        count(number)
    );
    let protection = match ask(owner, &question, MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES if is_encrypted => Protection::Same,
        IDYES => match encryption::new_vault(owner, Purpose::Export) {
            Some((vault, key)) => Protection::New(vault, key),
            None => return,
        },
        IDNO => {
            let warning = "The exported file will be plain text. Anyone who gets it, or finds it on \
                           a USB stick, in a synced folder or in an email, can read every snippet \
                           in it.\n\nExport without encryption?";
            if ask(owner, warning, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
                return;
            }
            Protection::None
        }
        _ => return,
    };
    let path = match files::choose_new(owner, &suggested_name()) {
        Ok(Some(path)) => path,
        Ok(None) => return,
        Err(error) => return report_dialog_error(owner, &error),
    };
    if panel::with_library(|library| library.store().owns(&path)) != Some(false) {
        show_error(
            owner,
            "That is the file that Clipboard Shelf itself uses. Nothing was exported. \
             Choose another name or folder.",
        );
        return;
    }
    let result = panel::with_library(|library| {
        let contents = library.for_export(protection)?;
        storage::export(&path, &contents)
    });
    match result {
        Some(Ok(())) => {
            let text = format!("Exported {} to:\n\n{}", count(number), path.display());
            ask(owner, &text, MB_OK | MB_ICONINFORMATION);
        }
        Some(Err(error)) => show_error(
            owner,
            &format!(
                "The snippets could not be exported.\n\n{}\n{error}",
                path.display()
            ),
        ),
        None => {}
    }
}

fn suggested_name() -> String {
    let now = unsafe {
        let mut now = zeroed();
        GetLocalTime(&mut now);
        now
    };
    format!(
        "Clipboard Shelf export {:04}-{:02}-{:02}.json",
        now.wYear, now.wMonth, now.wDay
    )
}

fn report_dialog_error(owner: HWND, error: &std::io::Error) {
    show_error(
        owner,
        &format!("The window for choosing a file could not be opened.\n\n{error}"),
    );
}

pub fn import(owner: HWND) {
    let path = match files::choose_existing(owner) {
        Ok(Some(path)) => path,
        Ok(None) => return,
        Err(error) => return report_dialog_error(owner, &error),
    };
    let Some(found) = read(owner, &path) else {
        return;
    };
    let total = found.len();
    let Some(new) = panel::with_library(|library| library.only_new(found)) else {
        return;
    };
    let here = match total - new.len() {
        0 => String::new(),
        number => format!(
            " {} in it are already here and will be left out.",
            count(number)
        ),
    };
    if new.is_empty() {
        let text = match total {
            0 => "This file has no snippets.",
            _ => "Nothing was added. Every snippet in this file is already here.",
        };
        ask(owner, text, MB_OK | MB_ICONINFORMATION);
        return;
    }
    let question = format!(
        "Add {} from this file?{here}\n\nYour own snippets and settings stay as they are.\n\n{}",
        count(new.len()),
        path.display()
    );
    if ask(owner, &question, MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return;
    }
    if let Some(Imported { added, lost_keys }) =
        panel::import(owner, new, settings_window::uses_keys)
    {
        let keys = match lost_keys {
            0 => String::new(),
            1 => "\n\n1 hotkey was left out, because its keys are already used here.".to_owned(),
            number => format!(
                "\n\n{number} hotkeys were left out, because their keys are already used here."
            ),
        };
        let text = format!("Added {}.{keys}", count(added));
        ask(owner, &text, MB_OK | MB_ICONINFORMATION);
    }
}

/// Reads the file and asks for its password if it has one. None: the user was
/// told, or gave up.
fn read(owner: HWND, path: &Path) -> Option<Vec<Loose>> {
    let fail = |reason: &str| {
        let text = format!("Nothing was added. {reason}\n\n{}", path.display());
        show_error(owner, &text);
        None
    };
    let contents = match storage::import(path) {
        Ok(contents) => contents,
        Err(LoadError::Newer) => {
            return fail("The file was made by a newer version of Clipboard Shelf.");
        }
        Err(LoadError::Damaged(reason)) => {
            return fail(&format!(
                "This is not a Clipboard Shelf file, or it is damaged.\n({reason})"
            ));
        }
        Err(LoadError::Missing) => return fail("The file is gone."),
        Err(LoadError::Unreadable(error)) => {
            return fail(&format!("Windows could not read the file.\n({error})"));
        }
    };
    let key = match &contents.vault {
        Some(vault) => match lock::key_for(vault) {
            Some(key) => Some(key),
            None => Some(encryption::ask_key(owner, vault, Purpose::Export)?.0),
        },
        None => None,
    };
    match library::open_all(contents, key.as_deref()) {
        Some(found) => Some(found),
        None => fail("Some snippets in it were changed or damaged."),
    }
}
