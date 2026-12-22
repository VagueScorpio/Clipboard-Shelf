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
/// Older or narrower marks with the same purpose.
const OTHER_MARKS: [&str; 2] = ["CanIncludeInClipboardHistory", "Clipboard Viewer Ignore"];

fn format(name: &str) -> u32 {
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

fn has_mark() -> bool {
    [PRIVATE_MARK]
        .into_iter()
        .chain(OTHER_MARKS)
        .any(|name| unsafe { IsClipboardFormatAvailable(format(name)) } != 0)
}

/// Text from the clipboard.
pub struct Text {
    pub text: String,
    /// Carried one of the marks above.
    pub private: bool,
}

/// None if the clipboard holds no text or cannot be opened.
pub fn get_text(owner: HWND) -> Option<Text> {
    unsafe {
        let _opened = Opened::new(owner).ok()?;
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
        Some(Text {
            text,
            private: has_mark(),
        })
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
