//! Exporting snippets to a file and importing them from one.
//!
//! An export has the format of `snippets.json`. The settings are optional.

use crate::encryption::{self, Purpose};
use crate::library::{self, Imported, Loose, Protection};
use crate::settings::Settings;
use crate::storage::{self, Exported, LoadError};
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
    let question = format!(
        "Export {}. Do you want to include your settings too?\n\n\
         Yes: snippets and settings, for example to move to another PC. The settings are your \
         options and the keys for each action. They stay readable even if you encrypt the file.\n\n\
         No: only the snippets.",
        count(number)
    );
    let with_settings = match ask(owner, &question, MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES => true,
        IDNO => false,
        _ => return,
    };
    let how = if is_encrypted {
        "It opens with the password and the recovery key that you use now, \
         also if you change the password here later."
    } else {
        "You choose a password for the file."
    };
    let question = format!(
        "Do you want to encrypt the {} in the file?\n\n\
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
        storage::export(&path, &contents, with_settings.then(|| library.settings()))
    });
    match result {
        Some(Ok(())) => {
            let more = if with_settings {
                " and your settings"
            } else {
                ""
            };
            let text = format!("Exported {}{more} to:\n\n{}", count(number), path.display());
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
    let Some((found, settings)) = read(owner, &path) else {
        return;
    };
    let total = found.len();
    let Some((new, settings)) = panel::with_library(|library| {
        let settings = settings.filter(|settings| settings != library.settings());
        (library.only_new(found), settings)
    }) else {
        return;
    };
    let here = match total - new.len() {
        0 => String::new(),
        number => format!(
            " {} in it are already here and will be left out.",
            count(number)
        ),
    };
    if new.is_empty() && settings.is_none() {
        let text = match total {
            0 => "This file has no snippets.",
            _ => "Nothing was added. Every snippet in this file is already here.",
        };
        ask(owner, text, MB_OK | MB_ICONINFORMATION);
        return;
    }
    let Some(settings) = choose_import(owner, &path, new.len(), &here, settings) else {
        return;
    };
    let has_settings = settings.is_some();
    // The boxes in Settings show the new keys afterwards, so they do not count.
    let is_taken = |combo| !has_settings && settings_window::uses_keys(combo);
    if let Some(Imported { added, lost_keys }) = panel::import(owner, new, settings, is_taken) {
        let keys = match lost_keys {
            0 => String::new(),
            1 => "\n\n1 hotkey was left out, because its keys are already used here.".to_owned(),
            number => format!(
                "\n\n{number} hotkeys were left out, because their keys are already used here."
            ),
        };
        let done = match (added, has_settings) {
            (0, _) => "Your settings were replaced.".to_owned(),
            (_, true) => format!("Added {}. Your settings were replaced.", count(added)),
            (_, false) => format!("Added {}.", count(added)),
        };
        ask(owner, &format!("{done}{keys}"), MB_OK | MB_ICONINFORMATION);
    }
}

/// Asks what to take from the file. None: nothing. Otherwise the settings to use,
/// if the user wants them. `settings` are those in the file that differ from here.
fn choose_import(
    owner: HWND,
    path: &Path,
    new: usize,
    here: &str,
    settings: Option<Settings>,
) -> Option<Option<Settings>> {
    let path = path.display();
    let Some(settings) = settings else {
        let question = format!(
            "Add {} from this file?{here}\n\nYour own snippets and settings stay as they are.\n\n{path}",
            count(new)
        );
        let answer = ask(owner, &question, MB_OKCANCEL | MB_ICONQUESTION);
        return (answer == IDOK).then_some(None);
    };
    if new == 0 {
        let question = format!(
            "This file has no new snippets, but it has settings that differ from yours. \
             Replace your settings with them?\n\n{path}"
        );
        let answer = ask(owner, &question, MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2);
        return (answer == IDYES).then_some(Some(settings));
    }
    let question = format!(
        "Add {} from this file?{here} It also has settings that differ from yours.\n\n\
         Yes: add the snippets and replace your settings.\n\n\
         No: add only the snippets.\n\n\
         Your own snippets stay as they are.\n\n{path}",
        count(new)
    );
    match ask(owner, &question, MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES => Some(Some(settings)),
        IDNO => Some(None),
        _ => None,
    }
}

/// Reads the file and asks for its password if it has one. None: the user was
/// told, or gave up.
fn read(owner: HWND, path: &Path) -> Option<(Vec<Loose>, Option<Settings>)> {
    let fail = |reason: &str| {
        let text = format!("Nothing was added. {reason}\n\n{}", path.display());
        show_error(owner, &text);
        None
    };
    let Exported { contents, settings } = match storage::import(path) {
        Ok(file) => file,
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
        Some(found) => Some((found, settings)),
        None => {
            fail("Some snippets in it were changed or damaged.");
            None
        }
    }
}
