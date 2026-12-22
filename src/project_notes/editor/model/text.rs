//! Places in the text and the edits that need no screen: inserting and deleting, Enter's list
//! continuation, ticking a task.

use crate::project_notes::editor::model::kind::{LineKind, classify, item, marker_len};

/// A place in the document: a line, and a column counted in chars (not bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }
}

/// The lines of `text` (split at `\n`; a trailing `\n` leaves a last empty line).
pub fn lines_of(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n").split('\n').map(str::to_string).collect()
}

/// `lines` joined with `\n`.
pub fn join(lines: &[String]) -> String {
    lines.join("\n")
}

/// Chars in line `line`.
pub fn line_len(lines: &[String], line: usize) -> usize {
    lines.get(line).map_or(0, |l| l.chars().count())
}

/// Byte offset of char `col` in `s` (the end when past it).
fn byte_at(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map_or(s.len(), |(b, _)| b)
}

/// `pos` moved into the document.
pub fn clamp(lines: &[String], pos: Pos) -> Pos {
    let line = pos.line.min(lines.len().saturating_sub(1));
    Pos::new(line, pos.col.min(line_len(lines, line)))
}

/// Insert `text` at `at` (a `\n` splits the line); returns the position after it.
pub fn insert(lines: &mut Vec<String>, at: Pos, text: &str) -> Pos {
    let at = clamp(lines, at);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let b = byte_at(&lines[at.line], at.col);
    let tail = lines[at.line].split_off(b);
    let mut parts = text.split('\n');
    let first = parts.next().unwrap_or("");
    lines[at.line].push_str(first);
    let mut end = Pos::new(at.line, at.col + first.chars().count());
    for part in parts {
        end = Pos::new(end.line + 1, part.chars().count());
        lines.insert(end.line, part.to_string());
    }
    lines[end.line].push_str(&tail);
    end
}

/// Delete from `from` to `to` (either order).
pub fn delete(lines: &mut Vec<String>, from: Pos, to: Pos) {
    let (a, b) = (clamp(lines, from.min(to)), clamp(lines, from.max(to)));
    let tail = lines[b.line][byte_at(&lines[b.line], b.col)..].to_string();
    let cut = byte_at(&lines[a.line], a.col);
    lines[a.line].truncate(cut);
    lines[a.line].push_str(&tail);
    lines.drain(a.line + 1..=b.line);
}

/// The text from `from` to `to` (either order), lines joined with `\n`.
pub fn range_text(lines: &[String], from: Pos, to: Pos) -> String {
    let (a, b) = (clamp(lines, from.min(to)), clamp(lines, from.max(to)));
    if a.line == b.line {
        return lines[a.line].chars().skip(a.col).take(b.col - a.col).collect();
    }
    let mut out: String = lines[a.line].chars().skip(a.col).collect();
    for l in &lines[a.line + 1..b.line] {
        out.push('\n');
        out.push_str(l);
    }
    out.push('\n');
    out.extend(lines[b.line].chars().take(b.col));
    out
}

/// Flip `[ ]` and `[x]` on a task line; false (nothing changed) on any other line.
pub fn toggle_task(lines: &mut [String], line: usize) -> bool {
    let Some(text) = lines.get(line) else { return false };
    let Some(it) = item(text) else { return false };
    let Some(checked) = it.task else { return false };
    let mark = if checked { ' ' } else { 'x' };
    let at = it.base + 1;
    lines[line] = lines[line].chars().enumerate().map(|(i, c)| if i == at { mark } else { c }).collect();
    true
}

/// Enter at `caret`: on an empty list item or quote the list ends (the line is cleared to its
/// indent, no new line); otherwise the line splits and the new one starts with the
/// continuation marker. Returns the new caret.
pub fn enter(lines: &mut Vec<String>, caret: Pos) -> Pos {
    let kinds = classify(lines);
    let line = caret.line.min(lines.len() - 1);
    let text = lines[line].clone();
    let kind = kinds[line];
    let marker = marker_len(&text, kind);
    let chars: Vec<char> = text.chars().collect();
    let listy = kind.is_list() || kind == LineKind::Quote;
    if listy && chars[marker.min(chars.len())..].iter().all(|c| c.is_whitespace()) {
        let indent = item(&text).map_or(0, |it| it.indent);
        lines[line] = " ".repeat(indent);
        return Pos::new(line, indent);
    }
    let col = if listy { caret.col.max(marker) } else { caret.col }.min(chars.len());
    let head: String = chars[..col].iter().collect();
    let tail: String = chars[col..].iter().collect();
    let cont = if let Some(it) = item(&text).filter(|_| listy) {
        let pad = " ".repeat(it.indent);
        let task = if it.task.is_some() { "[ ] " } else { "" };
        match it.number {
            Some((n, d)) => format!("{pad}{}{d} {task}", n.saturating_add(1)),
            None => format!("{pad}{} {task}", it.bullet),
        }
    } else if kind == LineKind::Quote {
        "> ".to_string()
    } else {
        String::new()
    };
    let at = cont.chars().count();
    let tail = if cont.is_empty() { tail } else { tail.trim_start().to_string() };
    lines[line] = head;
    lines.insert(line + 1, format!("{cont}{tail}"));
    Pos::new(line + 1, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ls(text: &str) -> Vec<String> {
        lines_of(text)
    }

    #[test]
    fn ticking_tasks() {
        let mut l = ls("- [ ] a");
        assert!(toggle_task(&mut l, 0));
        assert_eq!(l[0], "- [x] a");
        assert!(toggle_task(&mut l, 0));
        assert_eq!(l[0], "- [ ] a");
        let mut l = ls("plain\n  * [ ] b\n3. [X] c");
        assert!(!toggle_task(&mut l, 0));
        assert_eq!(l[0], "plain");
        assert!(toggle_task(&mut l, 1));
        assert!(toggle_task(&mut l, 2));
        assert_eq!((l[1].as_str(), l[2].as_str()), ("  * [x] b", "3. [ ] c"));
        let mut l = ls("- [ ]");
        assert!(toggle_task(&mut l, 0));
        assert_eq!(l[0], "- [x]");
        assert!(!toggle_task(&mut ls("- a"), 0));
    }

    fn pressed(text: &str, line: usize, col: usize) -> (Vec<String>, Pos) {
        let mut l = ls(text);
        let p = enter(&mut l, Pos::new(line, col));
        (l, p)
    }

    #[test]
    fn enter_continues_lists_and_quotes() {
        let (l, p) = pressed("- a", 0, 3);
        assert_eq!((l, p), (ls("- a\n- "), Pos::new(1, 2)));
        assert_eq!(pressed("* a", 0, 3).0, ls("* a\n* "));
        assert_eq!(pressed("3. a", 0, 4).0, ls("3. a\n4. "));
        assert_eq!(pressed("2) a", 0, 4).0, ls("2) a\n3) "));
        assert_eq!(pressed("- [x] done", 0, 10).0, ls("- [x] done\n- [ ] "));
        assert_eq!(pressed("  - [ ] a", 0, 9), (ls("  - [ ] a\n  - [ ] "), Pos::new(1, 8)));
        assert_eq!(pressed("1. [x] a", 0, 8).0, ls("1. [x] a\n2. [ ] "));
        assert_eq!(pressed("> q", 0, 3), (ls("> q\n> "), Pos::new(1, 2)));
    }

    #[test]
    fn enter_splits_and_ends_lists() {
        let (l, p) = pressed("- hello world", 0, 7);
        assert_eq!((l, p), (ls("- hello\n- world"), Pos::new(1, 2)));
        assert_eq!(pressed("plain text", 0, 5), (ls("plain\n text"), Pos::new(1, 0)));
        assert_eq!(pressed("a\nb", 0, 1).0, ls("a\n\nb"));
        for empty in ["- ", "- [ ] ", "1. ", "> ", "- [ ]"] {
            let (l, p) = pressed(empty, 0, empty.len());
            assert_eq!((l, p), (ls(""), Pos::new(0, 0)), "ending a list at {empty:?}");
        }
        assert_eq!(pressed("a\n  - ", 1, 4), (ls("a\n  "), Pos::new(1, 2)), "an indented item keeps its indent");
        assert_eq!(pressed("```\n- \n```", 1, 2).0, ls("```\n- \n\n```"), "no lists in code");
    }

    #[test]
    fn editing_primitives() {
        let mut l = ls("héllo\nworld");
        let end = insert(&mut l, Pos::new(0, 2), "X\nY\nZ");
        assert_eq!((l.clone(), end), (ls("héX\nY\nZllo\nworld"), Pos::new(2, 1)));
        delete(&mut l, Pos::new(2, 1), Pos::new(0, 2));
        assert_eq!(l, ls("héllo\nworld"));
        assert_eq!(range_text(&l, Pos::new(0, 1), Pos::new(1, 2)), "éllo\nwo");
        assert_eq!(range_text(&l, Pos::new(1, 3), Pos::new(1, 1)), "or");
        assert_eq!(join(&l), "héllo\nworld");
        assert_eq!(join(&ls("a\n")), "a\n");
        delete(&mut l, Pos::new(0, 0), Pos::new(1, 5));
        assert_eq!(l, ls(""));
    }
}
