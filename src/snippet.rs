//! One snippet, and the small text rules that go with it.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snippet {
    pub title: String,
    pub text: String,
    pub group: String,
    pub pinned: bool,
    /// Ask for blanks such as `{name}` before pasting. See `blanks.rs`.
    #[serde(default)]
    pub has_blanks: bool,
}

const TITLE_LENGTH: usize = 60;

/// Makes a title from the first line that is not blank.
pub fn title_from(text: &str) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default();
    // Tabs and other control characters would show as boxes in the list.
    let clean = |c: char| if c.is_control() { ' ' } else { c };
    if line.chars().count() <= TITLE_LENGTH {
        return line.chars().map(clean).collect();
    }
    let start: String = line.chars().take(TITLE_LENGTH - 1).map(clean).collect();
    format!("{}…", start.trim_end())
}

/// Windows text boxes only break lines at CR LF.
pub fn for_text_box(text: &str) -> String {
    // Text boxes stop at a zero character, so show a stand-in for it.
    text.replace('\0', "\u{2400}")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

/// Turns text box contents back into snippet text.
///
/// Unchanged text keeps its original bytes. Edited text keeps the original's
/// line ending style where it had a single one.
pub fn from_text_box(edited: String, original: &str) -> String {
    if edited == for_text_box(original) {
        return original.to_owned();
    }
    let has_plain_lf = original.replace("\r\n", "").contains('\n');
    if has_plain_lf && !original.contains('\r') {
        edited.replace("\r\n", "\n")
    } else {
        edited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_uses_first_line_with_text() {
        assert_eq!(title_from("\r\n   \n  Hello there \nmore"), "Hello there");
        assert_eq!(title_from("a\tb"), "a b");
        assert_eq!(title_from(" \n\t"), "");
    }

    #[test]
    fn long_title_is_cut_by_characters_not_bytes() {
        let title = title_from(&"é😀".repeat(50));
        assert_eq!(title.chars().count(), TITLE_LENGTH);
        assert!(title.ends_with('…'));
        assert_eq!(title_from(&"x".repeat(60)), "x".repeat(60));
    }

    #[test]
    fn untouched_text_is_kept_exactly() {
        for text in [
            "a\nb",
            "a\r\nb",
            "a\rb",
            "a\nb\r\nc\rd",
            "",
            "\n",
            "tail \n\n",
            "a\0b",
        ] {
            assert_eq!(from_text_box(for_text_box(text), text), text);
        }
    }

    #[test]
    fn edited_text_keeps_line_ending_style() {
        assert_eq!(from_text_box("a\r\nb\r\nc".into(), "a\nb"), "a\nb\nc");
        assert_eq!(from_text_box("a\r\nb\r\nc".into(), "a\r\nb"), "a\r\nb\r\nc");
        assert_eq!(from_text_box("a\r\nb".into(), ""), "a\r\nb");
    }
}
