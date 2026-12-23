// No console window behind the app.
#![windows_subsystem = "windows"]

mod app;
mod args;
mod blanks;
mod capture;
mod clipboard;
mod combo;
mod editor;
mod encryption;
mod files;
mod fill;
mod folder;
mod form;
mod hotkeys;
mod instance;
mod keybox;
mod library;
mod lock;
mod opening;
mod panel;
mod paste;
mod prompt;
mod search;
mod settings;
mod settings_window;
mod snippet;
mod startup;
mod storage;
mod transfer;
mod tray;
mod vault;
mod win;

use instance::Claim;
use std::process::ExitCode;
use std::ptr::null_mut;
use windows_sys::Win32::UI::Controls::{
    ICC_LISTVIEW_CLASSES, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
};

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [flag, rest @ ..] = &args[..]
        && flag == files::FLAG
    {
        return files::run_helper(rest);
    }
    let mode = args::parse(args.into_iter());
    let problem = match instance::claim(mode) {
        Claim::HandedOver => return ExitCode::SUCCESS,
        Claim::NoAnswer => {
            "Clipboard Shelf is already running but did not answer. \
             It may be running as administrator. Close it in Task Manager, then try again."
        }
        Claim::First => {
            // Turns on the current Windows look for buttons and lists.
            unsafe {
                InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                    dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                    dwICC: ICC_STANDARD_CLASSES | ICC_LISTVIEW_CLASSES,
                });
            }
            if app::run(mode) {
                return ExitCode::SUCCESS;
            }
            "Windows could not start Clipboard Shelf."
        }
    };
    win::show_error(null_mut(), problem);
    ExitCode::FAILURE
}
