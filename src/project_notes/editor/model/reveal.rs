//! What of a note's raw syntax is shown: Obsidian's live preview shows it only where the caret
//! touches it. A line's marker (`## `, `- [ ] `, `> `) hangs left of its text, so showing it
//! moves nothing; inline syntax (`**`, a link's address) shows only for the piece of text the
//! caret is in or beside, so a caret that only passes a line moves nothing either. A code block or
//! a table the caret is in shows its source whole.

use std::ops::Range;

use crate::project_notes::editor::model::inline::{self, Span};
use crate::project_notes::editor::model::{self, LineKind, Pos};

/// The raw syntax shown in one layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reveal {
    /// The caret's lines (see [`model::raw_lines`]): headings here show their marker, rules and
    /// code fences their source.
    pub lines: Range<usize>,
    /// The first of `lines` shows its list or quote marker: the caret (or the selection's
    /// start) is inside it. The lines after it always do, being selected from their start.
    pub first_marker: bool,
    /// The line and the source columns whose inline syntax shows.
    pub inline: Option<(usize, Range<usize>)>,
    /// The tables shown as their source, by their header's line.
    pub tables: Vec<usize>,
}

impl Reveal {
    pub fn new(lines: &[String], kinds: &[LineKind], caret: Pos, selection: Option<(Pos, Pos)>, focused: bool) -> Reveal {
        let shown = model::raw_lines(kinds, caret.line, selection.map(|(a, b)| (a.line, b.line)), focused);
        if shown.is_empty() {
            return Reveal::default();
        }
        let from = selection.map_or(caret, |(a, _)| a);
        let marker = |line: usize| model::marker_len(&lines[line], kinds[line]);
        let first_marker = from.col < marker(from.line);
        let whole = |kind: LineKind| kind.is_code_block() || kind.is_table() || kind == LineKind::Rule;
        let inline = (!whole(kinds[caret.line]))
            .then(|| {
                let marker = marker(caret.line);
                let content: String = lines[caret.line].chars().skip(marker).collect();
                let at = group_at(&inline::spans(&content), &content, caret.col.checked_sub(marker)?)?;
                Some((caret.line, at.start + marker..at.end + marker))
            })
            .flatten();
        let tables = shown.clone().filter(|&l| kinds[l] == LineKind::TableHead).collect();
        Reveal { lines: shown, first_marker, inline, tables }
    }

    /// Whether `line`, of `kind`, shows its marker (or, for a rule or a fence, its source).
    pub fn marker(&self, line: usize, kind: LineKind) -> bool {
        self.lines.contains(&line) && (line > self.lines.start || self.first_marker || !(kind.is_list() || kind == LineKind::Quote))
    }

    /// The source columns of `line` whose inline syntax shows (empty: none).
    pub fn inline(&self, line: usize) -> Range<usize> {
        self.inline.as_ref().filter(|(l, _)| *l == line).map_or(0..0, |(_, r)| r.clone())
    }
}

/// The styled text of `content` (whose spans are `spans`) that column `col` is in or beside, with
/// all its syntax: from the first marker before it to the last one after it. Text shown as
/// something other than its source counts as styled.
fn group_at(spans: &[Span], content: &str, col: usize) -> Option<Range<usize>> {
    let len = content.chars().count();
    let plain = |s: &Span| {
        let source = content.chars().skip(s.src.start).take(s.src.len());
        !(s.bold || s.italic || s.code || s.link.is_some() || s.strike) && s.text.chars().eq(source)
    };
    let mut start = 0;
    for run in spans.chunk_by(|a, b| plain(a) == plain(b)) {
        if plain(&run[0]) {
            start = run[run.len() - 1].src.end;
            continue;
        }
        let last = run[run.len() - 1].src.end;
        // Its closing syntax goes up to the next shown text.
        let end = spans.iter().map(|s| s.src.start).find(|s| *s >= last).unwrap_or(len);
        if (start..=end).contains(&col) {
            return Some(start..end);
        }
        start = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, line: usize, col: usize) -> Reveal {
        let lines = model::lines_of(text);
        let kinds = model::classify(&lines);
        Reveal::new(&lines, &kinds, Pos::new(line, col), None, true)
    }

    #[test]
    fn inline_syntax_shows_only_where_the_caret_touches_it() {
        let text = "one **bold** and [a](url) end";
        assert_eq!(at(text, 0, 0).inline, None);
        assert_eq!(at(text, 0, 3).inline, None);
        for col in [4, 8, 12] {
            assert_eq!(at(text, 0, col).inline, Some((0, 4..12)), "col {col}");
        }
        assert_eq!(at(text, 0, 14).inline, None);
        for col in [17, 19, 25] {
            assert_eq!(at(text, 0, col).inline, Some((0, 17..25)), "col {col}");
        }
        assert_eq!(at(text, 0, 29).inline, None);
    }

    #[test]
    fn nested_syntax_shows_as_a_whole_and_columns_count_the_marker() {
        assert_eq!(at("- **a *b* c**", 0, 7).inline, Some((0, 2..13)));
        assert_eq!(at("- **a**", 0, 1).inline, None, "in the marker");
        assert_eq!(at("**a**", 0, 5).inline, Some((0, 0..5)), "at the end of the line");
    }

    #[test]
    fn a_marker_shows_with_the_caret_in_it_and_a_headings_on_its_whole_line() {
        let shown = |text: &str, col: usize| {
            let kinds = model::classify(&model::lines_of(text));
            at(text, 0, col).marker(0, kinds[0])
        };
        assert!(shown("- a", 0) && shown("- a", 1));
        assert!(!shown("- a", 2) && !shown("- a", 3));
        assert!(shown("- [ ] a", 5) && !shown("- [ ] a", 6));
        assert!(shown("> q", 1) && !shown("> q", 2));
        assert!(shown("## h", 0) && shown("## h", 4));
        assert!(!at("a\n# h", 0, 0).marker(1, LineKind::Heading(1)));
    }

    #[test]
    fn a_selection_shows_the_markers_it_covers() {
        let lines = model::lines_of("- a\n- b\n- c");
        let kinds = model::classify(&lines);
        let r = Reveal::new(&lines, &kinds, Pos::new(1, 3), Some((Pos::new(0, 2), Pos::new(1, 3))), true);
        let shown: Vec<bool> = (0..3).map(|n| r.marker(n, kinds[n])).collect();
        assert_eq!(shown, [false, true, false]);
        assert_eq!(Reveal::new(&lines, &kinds, Pos::new(0, 0), None, false), Reveal::default(), "nothing without the keyboard");
    }

    #[test]
    fn code_and_rules_have_no_inline_syntax() {
        assert_eq!(at("```\n**a**\n```", 1, 2), Reveal { lines: 0..3, ..Reveal::default() });
        assert_eq!(at("***", 0, 1).inline, None);
    }
}
