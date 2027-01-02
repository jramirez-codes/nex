//! What a note's text says: its title, the file stem a title gives, and its checkboxes.

use super::UNTITLED;

/// The lines of `text` that aren't in fenced code (the fence lines themselves aren't either).
fn prose_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut fenced = false;
    text.lines().filter(move |line| {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            return false;
        }
        !fenced
    })
}

/// `title` as a file stem: lowercase ASCII letters and digits, every other run of characters
/// one `-`, none at either end, at most 60 characters; `untitled` when nothing is left.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(60);
    let out = out.trim_end_matches('-');
    if out.is_empty() { UNTITLED.to_lowercase() } else { out.to_string() }
}

/// The text's title: its first line that is a level-1 heading (`# Title`), trimmed, outside
/// fenced code; `None` when it has none or it's empty.
pub fn title_of(text: &str) -> Option<String> {
    let title = prose_lines(text).find_map(|l| l.strip_prefix("# "))?.trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// The title of `body` when it starts (past blank lines) with a `# ` heading line.
pub(super) fn title_of_leading(body: &str) -> Option<String> {
    let first = body.trim_start().lines().next()?;
    first.starts_with("# ").then(|| title_of(first)).flatten()
}

/// Whether `line` is a checkbox list item, and if so whether it's ticked.
pub(super) fn checkbox(line: &str) -> Option<bool> {
    let t = line.trim_start_matches([' ', '\t']);
    let after_marker = match t.as_bytes().first()? {
        b'-' | b'*' | b'+' => &t[1..],
        b'0'..=b'9' => {
            let digits = t.bytes().take_while(u8::is_ascii_digit).count();
            let rest = &t[digits..];
            rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?
        }
        _ => return None,
    };
    let b = after_marker.strip_prefix(' ')?.strip_prefix('[')?;
    let mark = b.chars().next()?;
    let rest = &b[mark.len_utf8()..];
    let rest = rest.strip_prefix(']')?;
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    match mark {
        ' ' => Some(false),
        'x' | 'X' => Some(true),
        _ => None,
    }
}

/// `(ticked, all)`: the text's checkbox list items (`- [ ]`, `- [x]`, `* [X]`, `1. [ ]`, at
/// any indent), outside fenced code.
pub fn checkboxes(text: &str) -> (usize, usize) {
    prose_lines(text).filter_map(checkbox).fold((0, 0), |(ticked, all), t| (ticked + usize::from(t), all + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Release checklist — v0.21.0"), "release-checklist-v0-21-0");
        assert_eq!(slug("  ##  "), "untitled");
        assert_eq!(slug("Wave 5 ideas"), "wave-5-ideas");
        assert!(slug(&"word ".repeat(40)).len() <= 60);
        assert!(!slug(&"word ".repeat(40)).ends_with('-'));
    }

    #[test]
    fn titles() {
        assert_eq!(title_of("intro\n# First\n# Second\n").as_deref(), Some("First"));
        assert_eq!(title_of("## Not this\n#Nor this\n"), None);
        assert_eq!(title_of("```\n# in a fence\n```\n# Real  \n").as_deref(), Some("Real"));
        assert_eq!(title_of("~~~\n# in a fence\n~~~\n"), None);
        assert_eq!(title_of("# \n"), None);
        assert_eq!(title_of("nothing"), None);
    }

    #[test]
    fn counting_checkboxes() {
        assert_eq!(checkboxes("- [ ] a\n* [x] b\n1. [X] c\n  \t- [ ] d\n2) [ ] e\n+ [x]"), (3, 6));
        assert_eq!(checkboxes("```\n- [ ] no\n```\n"), (0, 0));
        assert_eq!(checkboxes("-[ ] no\n- [ ]x no\n- [] no\n- [y] no\n"), (0, 0));
        // A mark of more than one byte is no checkbox, and no panic.
        assert_eq!(checkboxes("- [✓] tick\n- [é]\n* [日] x\n"), (0, 0));
    }
}
