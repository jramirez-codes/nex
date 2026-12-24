//! Tables, as GitHub reads them: a header line, a line of dashes that says how each column is
//! aligned, then the rows. A row needs a `|`, so text typed right under a table is not one.
//! All columns here are the line's, in chars.

use std::ops::Range;

use crate::project_notes::editor::model::inline::{self, Span};

/// Which side of its column a cell's text is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// Where the `|` that part cells are: one after a `\` is text.
fn pipes(chars: &[char]) -> impl Iterator<Item = usize> + '_ {
    (0..chars.len()).filter(|&i| chars[i] == '|' && (i == 0 || chars[i - 1] != '\\'))
}

/// Whether `line` has a `|` that parts cells.
pub fn piped(line: &str) -> bool {
    line.contains('|') && pipes(&line.chars().collect::<Vec<_>>()).next().is_some()
}

/// The cells of a table's line, without the space around their text. The `|` at either end of the
/// line is optional; an empty cell is where its text would go.
pub fn cells(line: &str) -> Vec<Range<usize>> {
    let chars: Vec<char> = line.chars().collect();
    let trim = |r: Range<usize>| {
        let text = |i: &usize| !chars[*i].is_whitespace();
        match (r.clone().find(text), r.clone().rfind(text)) {
            (Some(a), Some(b)) => a..b + 1,
            _ => {
                let at = (r.start + 1).min(r.end);
                at..at
            }
        }
    };
    let whole = trim(0..chars.len());
    let mut out = Vec::new();
    let mut from = whole.start;
    for i in pipes(&chars) {
        if i > whole.start {
            out.push(trim(from..i));
        }
        from = i + 1;
    }
    if from < whole.end || out.is_empty() {
        out.push(trim(from..whole.end.max(from)));
    }
    out
}

/// How the columns are aligned, when `line` is the line of dashes under a table's header.
pub fn aligns(line: &str) -> Option<Vec<Align>> {
    if !line.contains('|') || !line.chars().all(|c| matches!(c, '|' | '-' | ':') || c.is_whitespace()) {
        return None;
    }
    let chars: Vec<char> = line.chars().collect();
    let align = |r: Range<usize>| {
        let cell = &chars[r];
        let (left, right) = (cell.first() == Some(&':'), cell.len() > 1 && cell.last() == Some(&':'));
        let dashes = &cell[usize::from(left)..cell.len() - usize::from(right)];
        (!dashes.is_empty() && dashes.iter().all(|c| *c == '-')).then_some(match (left, right) {
            (true, true) => Align::Center,
            (false, true) => Align::Right,
            _ => Align::Left,
        })
    };
    cells(line).into_iter().map(align).collect()
}

/// Whether `line` is the header of a table, going by the line after it: one of dashes with as many
/// cells.
pub fn heads(line: &str, next: &str) -> bool {
    piped(line) && aligns(next).is_some_and(|a| a.len() == cells(line).len())
}

/// Where the address is of the link that column `col` of `line`, a table's, is in: in its text or in
/// its address, as they are written. The cells are parsed one by one, as those of a rendered table are.
pub fn link_in_source(line: &str, col: usize) -> Option<Range<usize>> {
    let cell = cells(line).into_iter().find(|c| c.contains(&col))?;
    let text: String = line.chars().skip(cell.start).take(cell.len()).collect();
    let col = col - cell.start;
    let spans = inline::spans(&text);
    let (a, b) = spans.iter().find_map(|s| s.link.filter(|(a, b)| s.src.contains(&col) || (*a..*b).contains(&col)))?;
    Some(cell.start + a..cell.start + b)
}

/// A cell's `spans` with each `\|` in them shown as the `|` it stands for.
pub fn unescape_pipes(spans: Vec<Span>) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    for s in spans {
        if s.arrow || !s.text.contains("\\|") {
            out.push(s);
            continue;
        }
        let chars: Vec<char> = s.text.chars().collect();
        let piece = |r: Range<usize>| Span { src: s.src.start + r.start..s.src.start + r.end, text: chars[r].iter().collect(), ..s.clone() };
        let mut from = 0;
        for i in (1..chars.len()).filter(|&i| chars[i] == '|' && chars[i - 1] == '\\') {
            if from < i - 1 {
                out.push(piece(from..i - 1));
            }
            out.push(Span { text: "|".to_owned(), arrow: true, ..piece(i - 1..i + 1) });
            from = i + 1;
        }
        if from < chars.len() {
            out.push(piece(from..chars.len()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_notes::editor::model::inline::spans;

    fn texts(line: &str) -> Vec<String> {
        let chars: Vec<char> = line.chars().collect();
        cells(line).into_iter().map(|r| chars[r].iter().collect()).collect()
    }

    #[test]
    fn a_line_is_parted_at_its_pipes() {
        assert_eq!(texts("| a | b c |"), ["a", "b c"]);
        assert_eq!(texts("a|b"), ["a", "b"], "the outer pipes are optional");
        assert_eq!(texts("  | a | b |  "), ["a", "b"]);
        assert_eq!(texts("| a || c |"), ["a", "", "c"]);
        assert_eq!(texts("a |"), ["a"]);
        assert_eq!(texts("| é | 日本 |"), ["é", "日本"]);
        assert_eq!(texts(r"| a \| b | c \|"), [r"a \| b", r"c \|"], "an escaped pipe is text");
        assert_eq!(texts("|"), [""]);
        assert_eq!(texts("||"), [""]);
        assert_eq!(texts(""), [""]);
    }

    #[test]
    fn the_dashes_say_the_alignment() {
        use Align::*;
        assert_eq!(aligns("| --- | :-- | :-: | --: |"), Some(vec![Left, Left, Center, Right]));
        assert_eq!(aligns("-|-"), Some(vec![Left, Left]));
        assert_eq!(aligns("---"), None, "a rule");
        assert_eq!(aligns("| --- | |"), None);
        assert_eq!(aligns("| : |"), None);
        assert_eq!(aligns("| a |"), None);
        assert_eq!(aligns("| - - |"), None);
    }

    #[test]
    fn a_header_has_as_many_cells_as_its_dashes() {
        assert!(heads("| a | b |", "|---|---|"));
        assert!(heads("a | b", "--- | ---"));
        assert!(!heads("| a | b |", "|---|"));
        assert!(!heads("a", "|---|"), "no pipe");
        assert!(!heads(r"a \| b", "|---|"));
    }

    #[test]
    fn an_escaped_pipe_shows_as_one() {
        let shown = |t: &str| unescape_pipes(spans(t)).into_iter().map(|s| (s.text, s.src)).collect::<Vec<_>>();
        assert_eq!(shown(r"a\|b"), [("a".into(), 0..1), ("|".into(), 1..3), ("b".into(), 3..4)]);
        assert_eq!(shown(r"`\|`"), [("|".into(), 1..3)], "in code too");
        assert_eq!(shown("ab"), [("ab".into(), 0..2)]);
    }
}
