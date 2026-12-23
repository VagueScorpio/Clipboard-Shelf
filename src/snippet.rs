//! One snippet, and the small text rules that go with it.

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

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
    // Room for all of it, because growing would leave copies in memory.
    let mut title = String::with_capacity(4 * TITLE_LENGTH);
    if line.chars().count() <= TITLE_LENGTH {
        title.extend(line.chars().map(clean));
        return title;
    }
    title.extend(line.chars().take(TITLE_LENGTH - 1).map(clean));
    title.truncate(title.trim_end().len());
    title.push('…');
    title
}

/// Windows text boxes only break lines at CR LF.
///
/// Made in one piece and wiped when dropped, so that no copies stay in memory.
pub fn for_text_box(text: &str) -> Zeroizing<String> {
    let extra = text.bytes().filter(|byte| b"\0\r\n".contains(byte)).count();
    let mut shown = Zeroizing::new(String::with_capacity(text.len() + 2 * extra));
    let mut before = ' ';
    for character in text.chars() {
        match character {
            // Text boxes stop at a zero character, so show a stand-in for it.
            '\0' => shown.push('\u{2400}'),
            '\n' if before == '\r' => {}
            '\r' | '\n' => shown.push_str("\r\n"),
            other => shown.push(other),
        }
        before = character;
    }
    shown
}

/// Turns text box contents back into snippet text.
///
/// Unchanged text keeps its original bytes. Edited text keeps the original's
/// line ending style where it had a single one.
pub fn from_text_box(mut edited: Zeroizing<String>, original: &str) -> String {
    if edited == for_text_box(original) {
        return original.to_owned();
    }
    if original.contains('\n') && !original.contains('\r') {
        let mut text = String::with_capacity(edited.len());
        for (at, line) in edited.split("\r\n").enumerate() {
            if at > 0 {
                text.push('\n');
            }
            text.push_str(line);
        }
        text
    } else {
        std::mem::take(&mut *edited)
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

    fn typed(text: &str) -> Zeroizing<String> {
        Zeroizing::new(text.to_owned())
    }

    #[test]
    fn edited_text_keeps_line_ending_style() {
        assert_eq!(from_text_box(typed("a\r\nb\r\nc"), "a\nb"), "a\nb\nc");
        assert_eq!(from_text_box(typed("a\r\nb\r\nc"), "a\r\nb"), "a\r\nb\r\nc");
        assert_eq!(from_text_box(typed("a\r\nb"), ""), "a\r\nb");
        // Mixed line ends have no single style to keep.
        assert_eq!(
            from_text_box(typed("a\r\nb\r\nc"), "a\nb\r\n"),
            "a\r\nb\r\nc"
        );
    }
}
