//! What kind of line each line is, read off its start and the code fences or table around it; and
//! what follows from the kinds: how long a line's marker is, how deep a list item is nested, which
//! lines are one code block or table (`table` reads the cells), which lines show their source.

pub mod table;

use std::ops::Range;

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
    /// A table's header.
    TableHead,
    /// The line of dashes under a table's header.
    TableRule,
    /// A row of a table's body.
    TableRow,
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

    /// A line of a table.
    pub fn is_table(self) -> bool {
        matches!(self, LineKind::TableHead | LineKind::TableRule | LineKind::TableRow)
    }
}

/// A list item's parts, read off a line.
pub(super) struct Item {
    pub(super) indent: usize,
    /// The bullet char (`-`, `*`, `+`), when it is a bullet.
    pub(super) bullet: char,
    /// The number and its `.` or `)`, when it is numbered.
    pub(super) number: Option<(u32, char)>,
    /// `Some(checked)` when the item's text starts with a checkbox.
    pub(super) task: Option<bool>,
    /// Chars of raw syntax at the start of the line.
    marker: usize,
    /// Chars of raw syntax up to (not including) the checkbox.
    pub(super) base: usize,
}

pub(super) fn item(line: &str) -> Option<Item> {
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

/// The kind of each line. Fences toggle; an unclosed fence runs to the end. A table starts at a
/// header with its dashes under it, and goes on while plain lines have a `|`.
pub fn classify(lines: &[String]) -> Vec<LineKind> {
    let mut in_fence = false;
    let mut kinds: Vec<LineKind> = Vec::with_capacity(lines.len());
    for (i, l) in lines.iter().enumerate() {
        let above = kinds.last().copied();
        kinds.push(if fence(l) {
            in_fence = !in_fence;
            LineKind::Fence
        } else if in_fence {
            LineKind::Code
        } else if above == Some(LineKind::TableHead) {
            LineKind::TableRule
        } else {
            let heads = |next: &String| table::heads(l, next) && kind_of(next) == LineKind::Paragraph;
            match kind_of(l) {
                LineKind::Paragraph if above.is_some_and(LineKind::is_table) && table::piped(l) => LineKind::TableRow,
                LineKind::Paragraph if lines.get(i + 1).is_some_and(heads) => LineKind::TableHead,
                kind => kind,
            }
        });
    }
    kinds
}

/// Whether `line` is a fence that opens a code block, not one that closes it.
pub fn opens_block(kinds: &[LineKind], line: usize) -> bool {
    kinds[line] == LineKind::Fence && kinds[..=line].iter().filter(|k| **k == LineKind::Fence).count() % 2 == 1
}

/// Whether `line` is three backticks and nothing else but space.
pub fn bare_fence(line: &str) -> bool {
    line.trim() == "```"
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
        // A table's first line alone says whether the list ends.
        LineKind::Blank | LineKind::Code | LineKind::TableRule | LineKind::TableRow => 0,
        // Text at the edge ends the list; indented text belongs to an item.
        _ => {
            if !line.starts_with([' ', '\t']) {
                open.clear();
            }
            0
        }
    }
}

/// The lines of the block holding `line`: a whole fenced code block (its fences and code) or a
/// whole table is one block; every other line is its own.
pub fn block(kinds: &[LineKind], line: usize) -> Range<usize> {
    if kinds.get(line).is_some_and(|k| k.is_table()) {
        let start = kinds[..=line].iter().rposition(|k| *k == LineKind::TableHead).unwrap_or(line);
        let rest = kinds[start + 1..].iter().take_while(|k| matches!(k, LineKind::TableRule | LineKind::TableRow));
        return start..start + 1 + rest.count();
    }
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
/// first to its last. A fenced code block or table the caret or selection touches is raw as a whole.
pub fn raw_lines(kinds: &[LineKind], caret_line: usize, selection: Option<(usize, usize)>, focused: bool) -> Range<usize> {
    if !focused || kinds.is_empty() {
        return 0..0;
    }
    let (a, b) = selection.map_or((caret_line, caret_line), |(a, b)| (a.min(b), a.max(b)));
    let (a, b) = (a.min(kinds.len() - 1), b.min(kinds.len() - 1));
    block(kinds, a).start..block(kinds, b).end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_notes::editor::model::lines_of;

    #[test]
    fn classifying_lines() {
        use LineKind::*;
        let k = |t: &str| classify(&lines_of(t));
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
    fn classifying_tables() {
        use LineKind::*;
        let k = |t: &str| classify(&lines_of(t));
        assert_eq!(k("a\n| a | b |\n|---|---|\n| 1 | 2 |\n\n| x |"), [Paragraph, TableHead, TableRule, TableRow, Blank, Paragraph]);
        assert_eq!(k("a | b\n--- | ---\nc | d\ntext"), [TableHead, TableRule, TableRow, Paragraph], "a row needs a pipe");
        assert_eq!(k("| a | b |\n|---|"), [Paragraph, Paragraph], "not a cell of dashes for each");
        assert_eq!(k("| a |\n---"), [Paragraph, Rule]);
        assert_eq!(k("| a |\n|---|\n| b |\n|---|\n| c |"), [TableHead, TableRule, TableRow, TableRow, TableRow], "one table");
        assert_eq!(k("| a |\n|---|\n- b | c\n| d |"), [TableHead, TableRule, Bullet { indent: 0 }, Paragraph]);
        assert_eq!(k("```\n| a |\n|---|\n```"), [Fence, Code, Code, Fence]);
        assert_eq!(k("| a |\n|---|\n```\n| b |\n```"), [TableHead, TableRule, Fence, Code, Fence]);
        assert_eq!(k("- a | b\n--- | ---"), [Bullet { indent: 0 }, Paragraph], "a list item heads no table");
        let kinds = k("x\n| a |\n|---|\n| b |\ny\n| a |\n|---|");
        for i in 1..4 {
            assert_eq!(block(&kinds, i), 1..4, "line {i}");
        }
        assert_eq!(block(&kinds, 4), 4..5);
        assert_eq!(block(&kinds, 6), 5..7);
        assert_eq!(raw_lines(&kinds, 2, None, true), 1..4);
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
            let lines = lines_of(t);
            list_levels(&lines, &classify(&lines))
        };
        assert_eq!(levels("- a\n  - b\n    - c\n- d"), [0, 1, 2, 0]);
        assert_eq!(levels("1. a\n   - b\n- c\n    - d\n        - e"), [0, 1, 0, 1, 2]);
        assert_eq!(levels("- a\n   - b\n  - c"), [0, 1, 1]);
        assert_eq!(levels("- a\n\n  - b\n  text\n  - c"), [0, 0, 1, 0, 1]);
        assert_eq!(levels("- a\ntext\n  - b"), [0, 0, 0]);
        assert_eq!(levels("- a\n  | x |\n|---|\n| y |\n  - b"), [0, 0, 0, 0, 1]);
    }

    #[test]
    fn opening_and_bare_fences() {
        let kinds = classify(&lines_of("```\na\n```\nb\n~~~\nc"));
        let opening: Vec<usize> = (0..kinds.len()).filter(|&i| opens_block(&kinds, i)).collect();
        assert_eq!(opening, [0, 4]);
        assert!(bare_fence("```") && bare_fence("  ``` "));
        assert!(!bare_fence("```sh") && !bare_fence("````") && !bare_fence("~~~") && !bare_fence("``"));
    }

    #[test]
    fn blocks_and_raw_lines() {
        let l = lines_of("a\n```\ncode\n\n```\nb\n```\nx");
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
        let two = classify(&lines_of("```\na\n```\n```\nb\n```"));
        assert_eq!(block(&two, 2), 0..3);
        assert_eq!(block(&two, 3), 3..6);
    }
}
