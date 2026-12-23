//! Using the clipboard. It is touched only when the user asks for it.

use crate::win::wide;
use std::io;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GlobalFree, HWND};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// Closes the clipboard again on every way out.
struct Opened;

impl Opened {
    /// Another program may hold the clipboard for a moment, so try for about
    /// a third of a second.
    fn new(owner: HWND) -> io::Result<Opened> {
        let mut tries = 0;
        while unsafe { OpenClipboard(owner) } == 0 {
            let error = io::Error::last_os_error();
            tries += 1;
            if tries == 12 {
                return Err(error);
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        Ok(Opened)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

/// Programs that record the clipboard, such as Windows clipboard history, skip
/// contents that carry this mark. Password managers use it.
const PRIVATE_MARK: &str = "ExcludeClipboardContentFromMonitorProcessing";
/// An older mark with the same purpose.
const OLD_PRIVATE_MARK: &str = "Clipboard Viewer Ignore";
/// Holds a number. Zero keeps the contents out of clipboard history.
const HISTORY_CHOICE: &str = "CanIncludeInClipboardHistory";

fn format(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

fn is_present(name: &str) -> bool {
    unsafe { IsClipboardFormatAvailable(format(name)) != 0 }
}

/// True if programs were asked not to record the contents. The clipboard must
/// be open.
unsafe fn is_private() -> bool {
    is_present(PRIVATE_MARK)
        || is_present(OLD_PRIVATE_MARK)
        || is_present(HISTORY_CHOICE) && !unsafe { history_is_allowed() }
}

/// A choice that cannot be read counts as a no.
unsafe fn history_is_allowed() -> bool {
    unsafe {
        let memory = GetClipboardData(format(HISTORY_CHOICE));
        if memory.is_null() || GlobalSize(memory as _) < 4 {
            return false;
        }
        let source = GlobalLock(memory as _);
        if source.is_null() {
            return false;
        }
        let choice = source.cast::<u32>().read_unaligned();
        GlobalUnlock(memory as _);
        choice != 0
    }
}

/// Text from the clipboard.
pub struct Text {
    pub text: String,
    /// Programs were asked not to record it.
    pub private: bool,
}

/// None if the clipboard holds no text or cannot be opened.
pub fn get_text(owner: HWND) -> Option<Text> {
    let _opened = Opened::new(owner).ok()?;
    unsafe {
        Some(Text {
            text: read_text()?,
            private: is_private(),
        })
    }
}

pub enum Captured {
    Text(String),
    NoText,
    /// Marked to stay out of clipboard history. The text was not read.
    Private,
    Busy,
}

/// Reads the text to save it as a snippet.
pub fn capture(owner: HWND) -> Captured {
    let Ok(_opened) = Opened::new(owner) else {
        return Captured::Busy;
    };
    unsafe {
        if is_private() {
            return Captured::Private;
        }
        read_text().map_or(Captured::NoText, Captured::Text)
    }
}

/// The clipboard must be open.
unsafe fn read_text() -> Option<String> {
    unsafe {
        let memory = GetClipboardData(CF_UNICODETEXT as u32);
        if memory.is_null() {
            return None;
        }
        let source = GlobalLock(memory as _);
        if source.is_null() {
            return None;
        }
        // The other program should end the text with a zero, but may not.
        let units = std::slice::from_raw_parts(source.cast::<u16>(), GlobalSize(memory as _) / 2);
        let end = units.iter().position(|unit| *unit == 0);
        let text = String::from_utf16_lossy(&units[..end.unwrap_or(units.len())]);
        GlobalUnlock(memory as _);
        Some(text)
    }
}

/// Changes each time any program changes the clipboard.
pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// The text stays on the clipboard after the app exits.
pub fn set_text(owner: HWND, text: &str, private: bool) -> io::Result<()> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(units.as_slice()));
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = place(owner, memory, &units, private);
        // Windows owns the memory only if it accepted it.
        if result.is_err() {
            GlobalFree(memory);
        }
        result
    }
}

unsafe fn place(
    owner: HWND,
    memory: windows_sys::Win32::Foundation::HGLOBAL,
    units: &[u16],
    private: bool,
) -> io::Result<()> {
    unsafe {
        let target = GlobalLock(memory);
        if target.is_null() {
            return Err(io::Error::last_os_error());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), target.cast(), units.len());
        GlobalUnlock(memory);

        let _opened = Opened::new(owner)?;
        if EmptyClipboard() == 0 {
            return Err(io::Error::last_os_error());
        }
        if private {
            mark_private()?;
        }
        if SetClipboardData(CF_UNICODETEXT as u32, memory as _).is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// Only the presence of the mark counts, not its contents.
unsafe fn mark_private() -> io::Result<()> {
    unsafe {
        let mark = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4);
        if mark.is_null() || SetClipboardData(format(PRIVATE_MARK), mark as _).is_null() {
            let error = io::Error::last_os_error();
            GlobalFree(mark);
            return Err(error);
        }
    }
    Ok(())
}

/// True if no other program has the clipboard open right now.
pub fn is_free(owner: HWND) -> bool {
    let free = unsafe { OpenClipboard(owner) } != 0;
    if free {
        drop(Opened);
    }
    free
}
