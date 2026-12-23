//! Matching snippets against what the user typed.

use crate::snippet::Snippet;
use crate::win::lower;
use zeroize::Zeroizing;

/// The typed words. A snippet matches if every word is in its title, group or
/// text, in any order and any letter case.
pub struct Query {
    words: Vec<Zeroizing<String>>,
}

/// How well a snippet matches. Lower comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Match {
    /// Every word is in the title, or nothing was typed.
    Title,
    Elsewhere,
}

impl Query {
    pub fn new(typed: &str) -> Query {
        Query {
            words: typed.split_whitespace().map(lower).collect(),
        }
    }

    pub fn check(&self, snippet: &Snippet) -> Option<Match> {
        let title = lower(&snippet.title);
        let mut missing = self
            .words
            .iter()
            .filter(|word| !title.contains(word.as_str()))
            .peekable();
        if missing.peek().is_none() {
            return Some(Match::Title);
        }
        let group = lower(&snippet.group);
        let text = lower(&snippet.text);
        missing
            .all(|word| group.contains(word.as_str()) || text.contains(word.as_str()))
            .then_some(Match::Elsewhere)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(typed: &str) -> Option<Match> {
        Query::new(typed).check(&Snippet {
            title: "Meeting reply".into(),
            text: "Thanks!\r\nSee you at the CAFÉ 漢字".into(),
            group: "Email".into(),
            pinned: false,
            has_blanks: false,
        })
    }

    #[test]
    fn nothing_typed_matches_everything() {
        assert_eq!(check(""), Some(Match::Title));
        assert_eq!(check("  \t "), Some(Match::Title));
    }

    #[test]
    fn searches_title_group_and_text_in_any_case() {
        assert_eq!(check("MEET"), Some(Match::Title));
        assert_eq!(check("reply meeting"), Some(Match::Title));
        assert_eq!(check("email"), Some(Match::Elsewhere));
        assert_eq!(check("café"), Some(Match::Elsewhere));
        assert_eq!(check("漢"), Some(Match::Elsewhere));
    }

    #[test]
    fn every_word_must_match_somewhere() {
        assert_eq!(check("reply email thanks"), Some(Match::Elsewhere));
        assert_eq!(check("reply missing"), None);
    }
}
