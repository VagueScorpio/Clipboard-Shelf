//! Asking for the password, and turning encryption on and off.

use crate::library::Library;
use crate::lock;
use crate::opening::report_save_error;
use crate::prompt::{self, Answer, Prompt};
use crate::storage::SaveError;
use crate::vault::{Key, Vault};
use crate::win::{ask, show_error};
use crate::{app, clipboard, editor, panel};
use std::io;
use std::ptr::null_mut;
use std::rc::Rc;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use zeroize::Zeroizing;

const SHORTEST: usize = 8;

/// What a password is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// The app's own file.
    Shelf,
    /// An exported file.
    Export,
}

/// The key, and true if the recovery key opened it. None: the user gave up.
pub fn unlock(vault: &Vault) -> Option<(Rc<Key>, bool)> {
    match lock::key_for(vault) {
        Some(key) => Some((key, false)),
        None => ask_key(null_mut(), vault, Purpose::Shelf),
    }
}

/// Like `unlock`, for any encrypted file.
pub fn ask_key(owner: HWND, vault: &Vault, purpose: Purpose) -> Option<(Rc<Key>, bool)> {
    let mut by_recovery = false;
    loop {
        let note = match (by_recovery, purpose) {
            (true, _) => "Type the recovery key that you saved for these snippets.",
            (false, Purpose::Export) => {
                "This file is encrypted. Type the password it was exported with."
            }
            (false, Purpose::Shelf) if editor::has_draft() => {
                "Your snippets are encrypted. Unlock to go on with your unsaved text."
            }
            (false, Purpose::Shelf) => "Your snippets are encrypted.",
        };
        let prompt = Prompt {
            title: match purpose {
                Purpose::Shelf => "Unlock Clipboard Shelf",
                Purpose::Export => "Import encrypted snippets",
            },
            note,
            note_lines: 1,
            fields: if by_recovery {
                &["&Recovery key"]
            } else {
                &["Pass&word"]
            },
            show: None,
            ok: "&Unlock",
            other: Some(if by_recovery {
                "Use &password"
            } else {
                "Use &recovery key"
            }),
        };
        let mut key = None;
        let answer = prompt::show(owner, &prompt, |typed| {
            let (found, name) = if by_recovery {
                (vault.recover(&typed[0]), "recovery key")
            } else {
                (vault.open(&typed[0]), "password")
            };
            key = found.map_err(|error| failed(&error))?;
            match key {
                Some(_) => Ok(()),
                None => Err(format!("That {name} is wrong. Nothing was changed.")),
            }
        });
        match answer {
            Answer::Ok => return key.map(|key| (Rc::new(key), by_recovery)),
            Answer::Other => by_recovery = !by_recovery,
            Answer::Cancel => return None,
        }
    }
}

fn failed(error: &io::Error) -> String {
    format!("This could not be done.\n\n{error}")
}

fn check_new(new: &str, again: &str) -> Result<(), String> {
    if new.chars().count() < SHORTEST {
        return Err(format!("Use at least {SHORTEST} characters."));
    }
    if new != again {
        return Err("The two passwords are not the same.".to_owned());
    }
    Ok(())
}

/// Asks for a new password and shows the recovery key. None: the user stopped.
pub fn new_vault(owner: HWND, purpose: Purpose) -> Option<(Vault, Rc<Key>)> {
    let mut made = None;
    let prompt = Prompt {
        title: match purpose {
            Purpose::Shelf => "Turn on encryption",
            Purpose::Export => "Encrypt the exported file",
        },
        note: "Choose a password of at least 8 characters. Several words are best.\r\n\
               You also get a recovery key, in case you forget the password. If you lose \
               both, nobody can open your snippets again.",
        note_lines: 4,
        fields: &["&New password", "&Repeat it"],
        show: None,
        ok: "&Next",
        other: None,
    };
    let answer = prompt::show(owner, &prompt, |typed| {
        check_new(&typed[0], &typed[1])?;
        made = Some(Vault::create(&typed[0]).map_err(|error| failed(&error))?);
        Ok(())
    });
    match (answer, made) {
        (Answer::Ok, Some((vault, key, recovery)))
            if show_recovery_key(owner, purpose, &recovery) =>
        {
            Some((vault, Rc::new(key)))
        }
        _ => None,
    }
}

/// Turns encryption on for the open library.
pub fn turn_on(owner: HWND) {
    let Some((vault, key)) = new_vault(owner, Purpose::Shelf) else {
        return;
    };
    let done = panel::with_library(|library| library.encrypt(vault.clone(), key.clone()));
    if !is_done(owner, done) {
        return;
    }
    let minutes = panel::with_library(|library| library.settings().lock_minutes);
    lock::unlock(vault, key, minutes.unwrap_or(0));
    offer_to_delete_kept_files(owner);
}

/// False: the user stopped.
fn show_recovery_key(owner: HWND, purpose: Purpose, recovery: &Zeroizing<String>) -> bool {
    let next = match purpose {
        Purpose::Shelf => "Encryption starts when you choose \"I saved it\".",
        Purpose::Export => "It is for the exported file only.",
    };
    let note = format!(
        "Write this down or print it, and keep it away from this computer. It opens your \
         snippets without the password. It is shown only now.\r\n{next}"
    );
    loop {
        let prompt = Prompt {
            title: "Your recovery key",
            note: &note,
            note_lines: 4,
            fields: &["Recovery &key"],
            show: Some(recovery),
            ok: "I &saved it",
            other: Some("&Copy"),
        };
        match prompt::show(owner, &prompt, |_| Ok(())) {
            Answer::Ok => return true,
            Answer::Cancel => return false,
            Answer::Other => {
                // Kept out of the clipboard history.
                if let Err(error) = clipboard::set_text(app::host(), recovery, true) {
                    panel::report_copy_error(owner, &error);
                }
            }
        }
    }
}

/// Damaged files from before can hold readable snippets.
fn offer_to_delete_kept_files(owner: HWND) {
    let files = panel::with_library(|library| library.store().kept_files()).unwrap_or_default();
    if files.is_empty() {
        return;
    }
    let names: Vec<_> = files
        .iter()
        .map(|file| file.display().to_string())
        .collect();
    let question = format!(
        "Encryption is on. These damaged files were kept from earlier, and they can hold \
         snippets that anyone can read:\n\n{}\n\nDelete them for good? This cannot be undone.",
        names.join("\n")
    );
    if ask(owner, &question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
        return;
    }
    for file in files {
        if let Err(error) = std::fs::remove_file(&file) {
            show_error(owner, &format!("{}\n\n{error}", file.display()));
        }
    }
}

fn check_password(vault: &Vault, typed: &str) -> Result<(), String> {
    match vault.open(typed) {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err("That password is wrong. Nothing was changed.".to_owned()),
        Err(error) => Err(failed(&error)),
    }
}

fn current_vault() -> Option<Vault> {
    panel::with_library(|library| library.vault().cloned()).flatten()
}

/// Turns encryption off for the open library.
pub fn turn_off(owner: HWND) {
    let Some(vault) = current_vault() else { return };
    let prompt = Prompt {
        title: "Turn off encryption",
        note: "Your snippets will be saved as plain text again. Anyone who can open the \
               file can read them.",
        note_lines: 2,
        fields: &["Pass&word"],
        show: None,
        ok: "&Turn off",
        other: None,
    };
    let answer = prompt::show(owner, &prompt, |typed| check_password(&vault, &typed[0]));
    if answer == Answer::Ok && is_done(owner, panel::with_library(Library::decrypt)) {
        lock::forget();
    }
}

pub fn change_password(owner: HWND) {
    let (Some(vault), Some(key)) = (current_vault(), lock::key()) else {
        return;
    };
    let mut new = None;
    let prompt = Prompt {
        title: "Change password",
        note: "Your recovery key stays the same.",
        note_lines: 1,
        fields: &["&Old password", "&New password", "&Repeat it"],
        show: None,
        ok: "&Change",
        other: None,
    };
    let answer = prompt::show(owner, &prompt, |typed| {
        check_new(&typed[1], &typed[2])?;
        check_password(&vault, &typed[0])?;
        new = Some(
            vault
                .with_password(&typed[1], &key)
                .map_err(|error| failed(&error))?,
        );
        Ok(())
    });
    if let (Answer::Ok, Some(vault)) = (answer, new) {
        let done = panel::with_library(|library| library.set_vault(vault.clone()));
        if is_done(owner, done) {
            lock::replace_vault(vault);
        }
    }
}

/// After the recovery key was used, the password is probably forgotten.
pub fn choose_password_after_recovery(library: &mut Library) {
    let (Some(vault), Some(key)) = (library.vault().cloned(), lock::key()) else {
        return;
    };
    let mut new = None;
    let prompt = Prompt {
        title: "Choose a new password",
        note: "Your recovery key worked, and it stays the same. Cancel keeps the old password.",
        note_lines: 2,
        fields: &["&New password", "&Repeat it"],
        show: None,
        ok: "&Change",
        other: None,
    };
    let answer = prompt::show(null_mut(), &prompt, |typed| {
        check_new(&typed[0], &typed[1])?;
        new = Some(
            vault
                .with_password(&typed[0], &key)
                .map_err(|error| failed(&error))?,
        );
        Ok(())
    });
    if let (Answer::Ok, Some(vault)) = (answer, new) {
        let done = library.set_vault(vault.clone());
        if is_done(null_mut(), Some(done)) {
            lock::replace_vault(vault);
        }
    }
}

/// True if the change was made. Tells the user about any problem.
fn is_done(owner: HWND, result: Option<Result<(), SaveError>>) -> bool {
    match result {
        Some(Ok(())) => true,
        Some(Err(error)) => {
            report_save_error(owner, &error);
            matches!(error, SaveError::OldBackup(_))
        }
        None => false,
    }
}
