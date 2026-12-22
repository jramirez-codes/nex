//! The editor's line model: the document as a list of lines, what kind of line each is, which
//! lines are shown raw, and the edits that don't need a screen (Enter's list continuation,
//! ticking a task, inserting and deleting text). Nothing here draws.

pub mod fold;
pub mod inline;
pub mod reveal;

use std::ops::Range;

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

/// What a line is, going by its start (and, for code, the fences around it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Blank,
    /// `#`×n then a space, or nothing yet; 7 or more `#` count as 6.
    Heading(u8),
    Paragraph,
    /// A horizontal rule: `---`, `***` or `___` (three or more of one char, spaces allowed).
    Rule,
    Bullet {
        indent: usize,
    },
    Ordered {
        indent: usize,
        n: u32,
    },
    Task {
        indent: usize,
        checked: bool,
    },
    Quote,
    /// A ``` or ~~~ line.
    Fence,
    /// A line inside a fence.
    Code,
}

impl LineKind {
    /// A bullet, numbered or task item.
    pub fn is_list(self) -> bool {
        matches!(self, LineKind::Bullet { .. } | LineKind::Ordered { .. } | LineKind::Task { .. })
    }

    /// A line of a fenced code block, its fences included.
    pub fn is_code_block(self) -> bool {
        matches!(self, LineKind::Fence | LineKind::Code)
    }
}

/// A list item's parts, read off a line.
struct Item {
    indent: usize,
    /// The bullet char (`-`, `*`, `+`), when it is a bullet.
    bullet: char,
    /// The number and its `.` or `)`, when it is numbered.
    number: Option<(u32, char)>,
    /// `Some(checked)` when the item's text starts with a checkbox.
    task: Option<bool>,
    /// Chars of raw syntax at the start of the line.
    marker: usize,
    /// Chars of raw syntax up to (not including) the checkbox.
    base: usize,
}

fn item(line: &str) -> Option<Item> {
    let chars: Vec<char> = line.chars().collect();
    let indent = chars.iter().take_while(|c| **c == ' ').count();
    let mut i = indent;
    let (mut bullet, mut number) = (' ', None);
    match chars.get(i)? {
        c @ ('-' | '*' | '+') => {
            bullet = *c;
            i += 1;
        }
        c if c.is_ascii_digit() => {
            let digits = chars[i..].iter().take_while(|c| c.is_ascii_digit()).count();
            let n: u32 = chars[i..i + digits].iter().collect::<String>().parse().ok()?;
            let delim = *chars.get(i + digits)?;
            if delim != '.' && delim != ')' {
                return None;
            }
            number = Some((n, delim));
            i += digits + 1;
        }
        _ => return None,
    }
    if *chars.get(i)? != ' ' {
        return None;
    }
    i += 1;
    let base = i;
    let rest: String = chars[i..].iter().collect();
    let (task, extra) = match rest.as_str() {
        "[ ]" => (Some(false), 3),
        "[x]" | "[X]" => (Some(true), 3),
        r if r.starts_with("[ ] ") => (Some(false), 4),
        r if r.starts_with("[x] ") || r.starts_with("[X] ") => (Some(true), 4),
        _ => (None, 0),
    };
    Some(Item { indent, bullet, number, task, marker: base + extra, base })
}

fn fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// The kind of each line. Fences toggle; an unclosed fence runs to the end.
pub fn classify(lines: &[String]) -> Vec<LineKind> {
    let mut in_fence = false;
    lines
        .iter()
        .map(|l| {
            if fence(l) {
                in_fence = !in_fence;
                return LineKind::Fence;
            }
            if in_fence {
                return LineKind::Code;
            }
            kind_of(l)
        })
        .collect()
}

/// Three or more of one of `-`, `*`, `_` and nothing but spaces besides.
fn is_rule(l: &str) -> bool {
    let mut marks = l.chars().filter(|c| !c.is_whitespace());
    let Some(first) = marks.next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    let mut n = 1;
    for c in marks {
        if c != first {
            return false;
        }
        n += 1;
    }
    n >= 3
}

fn kind_of(l: &str) -> LineKind {
    if l.trim().is_empty() {
        return LineKind::Blank;
    }
    if is_rule(l) {
        return LineKind::Rule;
    }
    let hashes = l.chars().take_while(|c| *c == '#').count();
    if hashes > 0 && matches!(l.chars().nth(hashes), None | Some(' ')) {
        return LineKind::Heading(hashes.min(6) as u8);
    }
    if let Some(it) = item(l) {
        return match (it.task, it.number) {
            (Some(checked), _) => LineKind::Task { indent: it.indent, checked },
            (None, Some((n, _))) => LineKind::Ordered { indent: it.indent, n },
            (None, None) => LineKind::Bullet { indent: it.indent },
        };
    }
    if l.starts_with('>') {
        return LineKind::Quote;
    }
    LineKind::Paragraph
}

/// Chars of raw syntax at the start of `line` (indent and `- [ ] `, `## `, `> `, `1. `):
/// what rendering hides.
pub fn marker_len(line: &str, kind: LineKind) -> usize {
    match kind {
        LineKind::Heading(_) => {
            let hashes = line.chars().take_while(|c| *c == '#').count();
            (hashes + 1).min(line.chars().count())
        }
        LineKind::Bullet { .. } | LineKind::Ordered { .. } | LineKind::Task { .. } => item(line).map_or(0, |it| it.marker),
        LineKind::Quote => {
            if line.starts_with("> ") {
                2
            } else {
                1
            }
        }
        LineKind::Rule => line.chars().count(),
        _ => 0,
    }
}

/// How deep each list line is nested (0 for a list's own level, and for lines of no list),
/// going by the items above it that are indented less, so 2, 3 and 4 spaces all nest one level.
pub fn list_levels(lines: &[String], kinds: &[LineKind]) -> Vec<usize> {
    let mut open: Vec<usize> = Vec::new();
    lines.iter().zip(kinds).map(|(line, kind)| nest(&mut open, line, *kind)).collect()
}

/// The indent of the list item in `line`, and those of the items above that it can be nested in.
pub fn nesting(lines: &[String], kinds: &[LineKind], line: usize) -> Option<(usize, Vec<usize>)> {
    let (LineKind::Bullet { indent } | LineKind::Ordered { indent, .. } | LineKind::Task { indent, .. }) = *kinds.get(line)? else {
        return None;
    };
    let mut open: Vec<usize> = Vec::new();
    for (text, kind) in lines[..line].iter().zip(kinds) {
        nest(&mut open, text, *kind);
    }
    Some((indent, open))
}

/// Go past a line, with the indents of the items `open` above it; the level it is at.
fn nest(open: &mut Vec<usize>, line: &str, kind: LineKind) -> usize {
    match kind {
        LineKind::Bullet { indent } | LineKind::Ordered { indent, .. } | LineKind::Task { indent, .. } => {
            while open.last().is_some_and(|i| *i >= indent) {
                open.pop();
            }
            open.push(indent);
            open.len() - 1
        }
        LineKind::Blank | LineKind::Code => 0,
        // Text at the edge ends the list; indented text belongs to an item.
        _ => {
            if !line.starts_with([' ', '\t']) {
                open.clear();
            }
            0
        }
    }
}

/// The lines of the block holding `line`: a whole fenced code block (its fences and code) is
/// one block; every other line is its own.
pub fn block(kinds: &[LineKind], line: usize) -> Range<usize> {
    if !kinds.get(line).is_some_and(|k| k.is_code_block()) {
        return line..line + 1;
    }
    let mut start = 0;
    let mut i = 0;
    while i < kinds.len() {
        if kinds[i] != LineKind::Fence {
            i += 1;
            continue;
        }
        start = i;
        i += 1;
        while i < kinds.len() && kinds[i] == LineKind::Code {
            i += 1;
        }
        // The closing fence, if there is one.
        if i < kinds.len() && kinds[i] == LineKind::Fence {
            i += 1;
        }
        if line < i {
            return start..i;
        }
    }
    start..kinds.len()
}

/// The lines shown raw while `focused`: the caret's line, or with a selection every line from its
/// first to its last. A fenced code block the caret or selection touches is raw as a whole.
pub fn raw_lines(kinds: &[LineKind], caret_line: usize, selection: Option<(usize, usize)>, focused: bool) -> Range<usize> {
    if !focused || kinds.is_empty() {
        return 0..0;
    }
    let (a, b) = selection.map_or((caret_line, caret_line), |(a, b)| (a.min(b), a.max(b)));
    let (a, b) = (a.min(kinds.len() - 1), b.min(kinds.len() - 1));
    block(kinds, a).start..block(kinds, b).end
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
pub fn byte_at(s: &str, col: usize) -> usize {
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

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The column of the start of the word before `col` (skipping spaces first).
pub fn word_left(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut i = col.min(chars.len());
    while i > 0 && chars[i - 1].is_whitespace() {
        i -= 1;
    }
    if i > 0 {
        let word = is_word(chars[i - 1]);
        while i > 0 && !chars[i - 1].is_whitespace() && is_word(chars[i - 1]) == word {
            i -= 1;
        }
    }
    i
}

/// The column of the end of the word after `col` (skipping spaces first).
pub fn word_right(line: &str, col: usize) -> usize {
    let chars: Vec<char> = line.chars().collect();
    let mut i = col.min(chars.len());
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    if i < chars.len() {
        let word = is_word(chars[i]);
        while i < chars.len() && !chars[i].is_whitespace() && is_word(chars[i]) == word {
            i += 1;
        }
    }
    i
}

/// The word (or run of spaces, or punctuation) holding `col`, as a column range.
pub fn word_at(line: &str, col: usize) -> Range<usize> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return 0..0;
    }
    let i = col.min(chars.len() - 1);
    let class = |c: char| {
        if c.is_whitespace() {
            0
        } else if is_word(c) {
            1
        } else {
            2
        }
    };
    let k = class(chars[i]);
    let mut a = i;
    while a > 0 && class(chars[a - 1]) == k {
        a -= 1;
    }
    let mut b = i + 1;
    while b < chars.len() && class(chars[b]) == k {
        b += 1;
    }
    a..b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ls(text: &str) -> Vec<String> {
        lines_of(text)
    }

    #[test]
    fn classifying_lines() {
        use LineKind::*;
        let k = |t: &str| classify(&ls(t));
        assert_eq!(k("# a\n## b\n### c\n#### d\n##### e"), [Heading(1), Heading(2), Heading(3), Heading(4), Heading(5)]);
        assert_eq!(k("###### f\n####### g"), [Heading(6), Heading(6)]);
        assert_eq!(k("---\n***\n___\n- - -\n--\n---x\n-*-"), [Rule, Rule, Rule, Rule, Paragraph, Paragraph, Paragraph]);
        assert_eq!(k("```\n---\n```"), [Fence, Code, Fence]);
        assert_eq!(k("#nospace"), [Paragraph]);
        assert_eq!(k("#\n##\n#x"), [Heading(1), Heading(2), Paragraph], "a heading before its space is typed");
        assert_eq!(k("- a\n* b\n+ c\n  - d"), [Bullet { indent: 0 }, Bullet { indent: 0 }, Bullet { indent: 0 }, Bullet { indent: 2 }]);
        assert_eq!(k("1. a\n12) b\n  3. c"), [Ordered { indent: 0, n: 1 }, Ordered { indent: 0, n: 12 }, Ordered { indent: 2, n: 3 }]);
        assert_eq!(
            k("- [ ] a\n- [x] b\n* [X] c\n  - [ ]\n1. [x] d\n- [y] e\n-x"),
            [
                Task { indent: 0, checked: false },
                Task { indent: 0, checked: true },
                Task { indent: 0, checked: true },
                Task { indent: 2, checked: false },
                Task { indent: 0, checked: true },
                Bullet { indent: 0 },
                Paragraph
            ]
        );
        assert_eq!(k("> q\n>x\n\n   \ntext"), [Quote, Quote, Blank, Blank, Paragraph]);
        assert_eq!(k("```rust\n# not a heading\n\n```\nafter"), [Fence, Code, Code, Fence, Paragraph]);
        assert_eq!(k("~~~\nx\n~~~"), [Fence, Code, Fence]);
        assert_eq!(k("```\nnever closed\n- x"), [Fence, Code, Code]);
    }

    #[test]
    fn marker_lengths() {
        let len = |t: &str| marker_len(t, kind_of(t));
        assert_eq!(len("## Title"), 3);
        assert_eq!(len("#### Title"), 5);
        assert_eq!(len("##"), 2);
        assert_eq!(len("- a"), 2);
        assert_eq!(len("  * a"), 4);
        assert_eq!(len("1. a"), 3);
        assert_eq!(len("10) a"), 4);
        assert_eq!(len("- [ ] a"), 6);
        assert_eq!(len("  - [x] a"), 8);
        assert_eq!(len("- [ ]"), 5);
        assert_eq!(len("> q"), 2);
        assert_eq!(len(">q"), 1);
        assert_eq!(len("plain"), 0);
        assert_eq!(marker_len("```", LineKind::Fence), 0);
    }

    #[test]
    fn nesting_goes_by_the_items_above() {
        let levels = |t: &str| {
            let lines = ls(t);
            list_levels(&lines, &classify(&lines))
        };
        assert_eq!(levels("- a\n  - b\n    - c\n- d"), [0, 1, 2, 0]);
        assert_eq!(levels("1. a\n   - b\n- c\n    - d\n        - e"), [0, 1, 0, 1, 2]);
        assert_eq!(levels("- a\n   - b\n  - c"), [0, 1, 1]);
        assert_eq!(levels("- a\n\n  - b\n  text\n  - c"), [0, 0, 1, 0, 1]);
        assert_eq!(levels("- a\ntext\n  - b"), [0, 0, 0]);
    }

    #[test]
    fn blocks_and_raw_lines() {
        let l = ls("a\n```\ncode\n\n```\nb\n```\nx");
        let kinds = classify(&l);
        assert_eq!(block(&kinds, 0), 0..1);
        for i in 1..=4 {
            assert_eq!(block(&kinds, i), 1..5, "line {i}");
        }
        assert_eq!(block(&kinds, 5), 5..6);
        assert_eq!(block(&kinds, 7), 6..8, "an unclosed fence runs to the end");
        assert_eq!(raw_lines(&kinds, 0, None, true), 0..1);
        assert_eq!(raw_lines(&kinds, 2, None, true), 1..5);
        assert_eq!(raw_lines(&kinds, 2, None, false), 0..0);
        assert_eq!(raw_lines(&kinds, 0, Some((0, 0)), true), 0..1);
        assert_eq!(raw_lines(&kinds, 5, Some((0, 5)), true), 0..6, "a selection takes every line");
        assert_eq!(raw_lines(&kinds, 0, Some((0, 2)), true), 0..5, "and a block it touches whole");
        assert_eq!(raw_lines(&kinds, 0, Some((5, 0)), true), 0..6, "either way round");
        let two = classify(&ls("```\na\n```\n```\nb\n```"));
        assert_eq!(block(&two, 2), 0..3);
        assert_eq!(block(&two, 3), 3..6);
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

    #[test]
    fn words() {
        assert_eq!(word_left("hello big world", 15), 10);
        assert_eq!(word_left("hello big world", 10), 6);
        assert_eq!(word_left("a, b", 3), 1);
        assert_eq!(word_right("hello big", 0), 5);
        assert_eq!(word_right("hello big", 5), 9);
        assert_eq!(word_at("hello big", 7), 6..9);
        assert_eq!(word_at("hello big", 5), 5..6);
        assert_eq!(word_at("", 0), 0..0);
    }
}
