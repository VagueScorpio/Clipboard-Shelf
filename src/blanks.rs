//! Fill-in blanks such as `{name}` inside a snippet's text.
//!
//! A blank is a name in braces. The name starts with a letter and holds only
//! letters, digits, spaces, `_` and `-`, so most braces in program code are
//! left alone. `{{name}}` stands for the literal text `{name}`. Every other
//! brace is ordinary text.

const NAME_LENGTH: usize = 40;

#[derive(Debug, PartialEq)]
enum Piece<'a> {
    Text(&'a str),
    Blank(&'a str),
}

/// The name at the start of `text`, if `end` follows it.
fn name_before<'a>(text: &'a str, end: &str) -> Option<&'a str> {
    let (name, _) = text.split_once('}')?;
    let allowed = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-');
    let is_name = name.starts_with(char::is_alphabetic)
        && !name.ends_with(' ')
        && name.chars().all(allowed)
        && name.chars().count() <= NAME_LENGTH;
    (is_name && text[name.len()..].starts_with(end)).then_some(name)
}

fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    // Where the ordinary text that is not in `found` yet begins.
    let mut start = 0;
    let mut at = 0;
    while let Some(offset) = text[at..].find('{') {
        let brace = at + offset;
        let inside = &text[brace + 1..];
        let escaped = inside
            .strip_prefix('{')
            .and_then(|inside| name_before(inside, "}}"));
        if let Some(name) = escaped {
            found.push(Piece::Text(&text[start..brace]));
            // One brace on each side stays.
            found.push(Piece::Text(&inside[..name.len() + 2]));
            at = brace + name.len() + 4;
            start = at;
        } else if let Some(name) = name_before(inside, "}") {
            found.push(Piece::Text(&text[start..brace]));
            found.push(Piece::Blank(name));
            at = brace + name.len() + 2;
            start = at;
        } else {
            at = brace + 1;
        }
    }
    found.push(Piece::Text(&text[start..]));
    found
}

fn is_same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Each blank once, in the order they appear. Letter case does not matter.
pub fn names(text: &str) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for piece in pieces(text) {
        if let Piece::Blank(name) = piece
            && !names.iter().any(|other| is_same(other, name))
        {
            names.push(name);
        }
    }
    names
}

/// The finished text. `values` go with `names`, in the same order. Braces in a
/// value are ordinary text.
pub fn fill(text: &str, values: &[String]) -> String {
    let names = names(text);
    let filled = pieces(text).into_iter().map(|piece| match piece {
        Piece::Text(text) => text,
        Piece::Blank(name) => names
            .iter()
            .position(|other| is_same(other, name))
            .and_then(|at| values.get(at))
            .map_or("", String::as_str),
    });
    // Joined in one piece, because growing would leave copies in memory.
    filled.collect::<Vec<_>>().concat()
}

/// True if filling in would change the text.
pub fn has_any(text: &str) -> bool {
    pieces(text).len() > 1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(text: &str, values: &[&str]) -> String {
        let values: Vec<String> = values.iter().map(|value| value.to_string()).collect();
        fill(text, &values)
    }

    #[test]
    fn each_blank_is_asked_once_in_order() {
        let text = "Dear {name},\r\nSee you on {date}. Bye {Name} {Straße 2}";
        assert_eq!(names(text), ["name", "date", "Straße 2"]);
        assert_eq!(
            filled(text, &["Ada", "1 May", "x"]),
            "Dear Ada,\r\nSee you on 1 May. Bye Ada x"
        );
    }

    #[test]
    fn values_are_used_as_typed() {
        assert_eq!(filled("{a}{b}", &["{b}", "{{a}}"]), "{b}{{a}}");
        assert_eq!(filled("[{a}]", &[""]), "[]");
    }

    #[test]
    fn double_braces_give_literal_ones() {
        assert_eq!(names("{{name}}"), [""; 0]);
        assert_eq!(filled("{{name}} {name}", &["Ada"]), "{name} Ada");
        assert_eq!(filled("{{{name}}}", &[]), "{{name}}");
        assert_eq!(filled("{{name}", &["Ada"]), "{Ada");
        assert_eq!(filled("{name}}", &["Ada"]), "Ada}");
    }

    #[test]
    fn other_braces_never_change() {
        let long = format!("{{{}}}", "x".repeat(NAME_LENGTH + 1));
        for text in [
            "",
            "{",
            "}}",
            "{{",
            "{}",
            "{{}}",
            "{0} {1:x}",
            r#"{"a":{"b":1}}"#,
            "if (x) { y(); }",
            "a { color: red }",
            "{ name }",
            "{name",
            "{two\nlines}",
            "漢{😀}字",
            &long,
        ] {
            assert!(!has_any(text), "{text}");
            assert_eq!(filled(text, &[]), text);
        }
        assert!(has_any("{name}") && has_any("{{name}}"));
    }
}
