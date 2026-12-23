//! Finds a folder that the app can save in.
//!
//! The exe's own folder always wins when it is writable. Otherwise the user
//! chooses one, remembered in one small file in their Windows profile. That
//! file is written only in this case.

use crate::storage::{self, FILE};
use crate::win::{ask, show_error, while_prompting, wide};
use std::fs;
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::MAX_PATH;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{IDOK, MB_ICONWARNING, MB_OKCANCEL};

fn home() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

fn note() -> Option<PathBuf> {
    let note = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("ClipboardShelf")
        .join("folder.txt");
    Some(note)
}

fn chosen() -> Option<PathBuf> {
    fs::read_to_string(note()?).ok().map(PathBuf::from)
}

/// Finds the folder without asking anything.
pub fn find_quietly() -> Option<PathBuf> {
    [home(), chosen()]
        .into_iter()
        .flatten()
        .find(|folder| storage::is_writable(folder))
}

/// Returns None if the user cancels.
pub fn find() -> Option<PathBuf> {
    if let Some(folder) = find_quietly() {
        return Some(folder);
    }
    let (home, note, chosen) = (home()?, note()?, chosen());

    let mut message = format!(
        "Clipboard Shelf can't save in its own folder:\n{}\n\n",
        home.display()
    );
    if let Some(folder) = chosen {
        message += &format!(
            "The folder you chose before isn't available:\n{}\n\n",
            folder.display()
        );
    }
    message += &format!(
        "Choose another folder for your snippets. The app remembers your choice in one small file:\n{}",
        note.display()
    );
    if ask(null_mut(), &message, MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return None;
    }
    loop {
        let folder = while_prompting(pick)?;
        if !storage::is_writable(&folder) {
            show_error(
                null_mut(),
                "Clipboard Shelf can't save there either. Choose another folder.",
            );
            continue;
        }
        if let Err(error) = settle(&home, &folder, &note) {
            show_error(
                null_mut(),
                &format!("That folder couldn't be set up.\n\n{error}"),
            );
            continue;
        }
        return Some(folder);
    }
}

/// Brings existing snippets along and remembers the choice.
fn settle(home: &Path, folder: &Path, note: &Path) -> std::io::Result<()> {
    let (from, to) = (home.join(FILE), folder.join(FILE));
    if from.exists() && !to.try_exists()? {
        // Not fs::copy, which would copy a read-only mark too.
        fs::write(to, fs::read(from)?)?;
    }
    if let Some(parent) = note.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(note, folder.to_string_lossy().as_bytes())
}

fn pick() -> Option<PathBuf> {
    unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let title = wide("Choose a folder for your snippets");
        let mut name = [0u16; MAX_PATH as usize];
        let mut info: BROWSEINFOW = zeroed();
        info.pszDisplayName = name.as_mut_ptr();
        info.lpszTitle = title.as_ptr();
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let item = SHBrowseForFolderW(&info);
        let found = !item.is_null() && SHGetPathFromIDListW(item, name.as_mut_ptr()) != 0;
        CoTaskMemFree(item as *const _);
        if com >= 0 {
            CoUninitialize();
        }
        let length = name.iter().position(|&unit| unit == 0)?;
        found.then(|| PathBuf::from(String::from_utf16_lossy(&name[..length])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::TestFolder;

    #[test]
    fn settle_copies_snippets_once_and_writes_the_note() {
        let (home, folder, profile) = (TestFolder::new(), TestFolder::new(), TestFolder::new());
        let note = profile.0.join("ClipboardShelf").join("folder.txt");
        home.write(FILE, "from home");
        settle(&home.0, &folder.0, &note).unwrap();
        assert_eq!(folder.read(FILE), "from home");
        assert_eq!(
            fs::read_to_string(&note).unwrap(),
            folder.0.to_string_lossy()
        );
        folder.write(FILE, "newer");
        settle(&home.0, &folder.0, &note).unwrap();
        assert_eq!(folder.read(FILE), "newer");
    }
}
