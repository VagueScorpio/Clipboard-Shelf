//! Putting text on the clipboard. The clipboard is touched only when the user
//! asks for it.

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

/// The text stays on the clipboard after the app exits.
pub fn set_text(owner: HWND, text: &str) -> io::Result<()> {
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(units.as_slice()));
        if memory.is_null() {
            return Err(io::Error::last_os_error());
        }
        let result = place(owner, memory, &units);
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
) -> io::Result<()> {
    unsafe {
        let target = GlobalLock(memory);
        if target.is_null() {
            return Err(io::Error::last_os_error());
        }
        std::ptr::copy_nonoverlapping(units.as_ptr(), target.cast(), units.len());
        GlobalUnlock(memory);

        let _opened = Opened::new(owner)?;
        if EmptyClipboard() == 0 || SetClipboardData(CF_UNICODETEXT as u32, memory as _).is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// True if no other program has the clipboard open right now.
pub fn is_free(owner: HWND) -> bool {
    let free = unsafe { OpenClipboard(owner) } != 0;
    if free {
        drop(Opened);
    }
    free
}
