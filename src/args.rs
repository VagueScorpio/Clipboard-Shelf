//! Command-line options.

/// How the app runs. `--tray` starts it in the tray without a panel, as Start
/// with Windows does. Otherwise Settings decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Show the panel, then exit when it closes.
    AsNeeded,
    /// Wait in the system tray.
    Tray,
}

pub fn parse(args: impl Iterator<Item = std::ffi::OsString>) -> Mode {
    if args.into_iter().any(|a| a.eq_ignore_ascii_case("--tray")) {
        Mode::Tray
    } else {
        Mode::AsNeeded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(args: &[&str]) -> Mode {
        parse(args.iter().map(Into::into))
    }

    #[test]
    fn default_is_as_needed() {
        assert_eq!(mode(&[]), Mode::AsNeeded);
        assert_eq!(mode(&["--trayx", "tray"]), Mode::AsNeeded);
    }

    #[test]
    fn tray_flag_ignores_case_and_position() {
        assert_eq!(mode(&["--tray"]), Mode::Tray);
        assert_eq!(mode(&["other", "--TRAY"]), Mode::Tray);
    }
}
