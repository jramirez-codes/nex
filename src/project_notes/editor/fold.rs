//! Folding, as in Obsidian: a heading folds what follows it up to the next heading of its level
//! or higher, a list item what is indented under it. [`Folds`] keeps which lines are folded
//! while the text changes around them.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::project_notes::editor::model::{self, LineKind};

/// The lines folding `line` would hide, or `None` when it has nothing to fold.
pub fn fold_range(lines: &[String], kinds: &[LineKind], line: usize) -> Option<Range<usize>> {
    let kind = *kinds.get(line)?;
    let start = line + 1;
    let end = match kind {
        LineKind::Heading(n) => (start..lines.len()).find(|&i| ends_section(kinds[i], n)).unwrap_or(lines.len()),
        k if k.is_list() => {
            let indent = indent_of(&lines[line]);
            let (mut i, mut end) = (start, start);
            while i < lines.len() {
                if kinds[i] == LineKind::Blank {
                    i += 1;
                } else if indent_of(&lines[i]) > indent {
                    // A fenced block comes whole, however its code is indented.
                    i = if kinds[i] == LineKind::Fence { model::block(kinds, i).end } else { i + 1 };
                    end = i;
                } else {
                    break;
                }
            }
            end
        }
        _ => return None,
    };
    let range = start..end;
    range.clone().any(|i| kinds[i] != LineKind::Blank).then_some(range)
}

/// Whether `line` has something to fold (what [`fold_range`] answers, without finding the end).
pub fn foldable(lines: &[String], kinds: &[LineKind], line: usize) -> bool {
    let Some(&kind) = kinds.get(line) else {
        return false;
    };
    if !matches!(kind, LineKind::Heading(_)) && !kind.is_list() {
        return false;
    }
    let Some(next) = (line + 1..lines.len()).find(|&i| kinds[i] != LineKind::Blank) else {
        return false;
    };
    match kind {
        LineKind::Heading(n) => !ends_section(kinds[next], n),
        _ => indent_of(&lines[next]) > indent_of(&lines[line]),
    }
}

/// Whether a line of `kind` ends the section under a heading of `level`.
fn ends_section(kind: LineKind, level: u8) -> bool {
    matches!(kind, LineKind::Heading(m) if m <= level)
}

/// The width of a line's leading white space, a tab counting as 4.
fn indent_of(line: &str) -> usize {
    line.chars()
        .map_while(|c| match c {
            ' ' => Some(1),
            '\t' => Some(4),
            _ => None,
        })
        .sum()
}

/// The folded lines of a note.
#[derive(Default)]
pub struct Folds {
    /// The folded headings and items.
    at: BTreeSet<usize>,
    /// The text `at` counts its lines in, kept while anything is folded, and its edit count.
    lines: Vec<String>,
    edits: u64,
    /// Counts the changes to what is folded, so a layout knows if it still fits.
    rev: u64,
}

impl Folds {
    pub fn rev(&self) -> u64 {
        self.rev
    }

    pub fn is_empty(&self) -> bool {
        self.at.is_empty()
    }

    pub fn is_folded(&self, line: usize) -> bool {
        self.at.contains(&line)
    }

    /// Fold `line`, or unfold it; nothing when it has nothing to fold. `edits` is the text's
    /// edit count (see [`sync`](Self::sync)).
    pub fn toggle(&mut self, lines: &[String], kinds: &[LineKind], edits: u64, line: usize) {
        if !self.at.remove(&line) {
            if !foldable(lines, kinds, line) {
                return;
            }
            self.at.insert(line);
        }
        self.changed();
        self.keep(lines, edits);
    }

    /// Follow the text to `edits`: a fold stays with its line as lines come and go above it, and
    /// goes when its line was deleted or has nothing to fold any more. A line that only became code
    /// (a fence was typed above it, and not closed yet) keeps its fold for when it no longer is.
    pub fn sync(&mut self, lines: &[String], kinds: &[LineKind], edits: u64) {
        if self.at.is_empty() || edits == self.edits {
            return;
        }
        let (old_len, new_len) = (self.lines.len(), lines.len());
        // The lines the two texts share at the start and, apart from those, at the end.
        let p = self.lines.iter().zip(lines).take_while(|(a, b)| a == b).count();
        let s = self.lines[p..].iter().rev().zip(lines[p..].iter().rev()).take_while(|(a, b)| a == b).count();
        let at: BTreeSet<usize> = self
            .at
            .iter()
            .filter_map(|&f| {
                let (now, same) = if f < p {
                    (f, true)
                } else if f >= old_len - s {
                    (f + new_len - old_len, true)
                } else if old_len == new_len || (f == p && f < new_len - s) {
                    (f, false)
                } else {
                    return None;
                };
                (foldable(lines, kinds, now) || same && kinds[now] == LineKind::Code).then_some(now)
            })
            .collect();
        if at != self.at {
            self.at = at;
            self.changed();
        }
        self.keep(lines, edits);
    }

    /// Unfold whatever hides `line`.
    pub fn show(&mut self, lines: &[String], kinds: &[LineKind], line: usize) {
        if self.at.is_empty() {
            return;
        }
        let before = self.at.len();
        self.at.retain(|&f| !fold_range(lines, kinds, f).is_some_and(|r| r.contains(&line)));
        if self.at.len() != before {
            self.changed();
            if self.at.is_empty() {
                self.lines.clear();
            }
        }
    }

    /// Which lines are hidden, by line.
    pub fn hidden(&self, lines: &[String], kinds: &[LineKind]) -> Vec<bool> {
        let mut hidden = vec![false; lines.len()];
        // Folds come in order, so a nested one is inside what its parent already marked.
        for &f in &self.at {
            if let Some(range) = fold_range(lines, kinds, f) {
                hidden[range].fill(true);
            }
        }
        hidden
    }

    fn changed(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// Remember the text the folds count their lines in; nothing while there are none.
    fn keep(&mut self, lines: &[String], edits: u64) {
        if self.at.is_empty() {
            self.lines.clear();
        } else {
            self.lines = lines.to_vec();
            self.edits = edits;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_notes::editor::model::{classify, lines_of};

    fn doc(text: &str) -> (Vec<String>, Vec<LineKind>) {
        let lines = lines_of(text);
        let kinds = classify(&lines);
        (lines, kinds)
    }

    fn range(text: &str, line: usize) -> Option<Range<usize>> {
        let (lines, kinds) = doc(text);
        fold_range(&lines, &kinds, line)
    }

    /// Fold `at` in `before`, then follow the text to `after`; returns the folded lines.
    fn synced(before: &str, at: usize, after: &str) -> Vec<usize> {
        let mut folds = Folds::default();
        let (lines, kinds) = doc(before);
        folds.toggle(&lines, &kinds, 1, at);
        assert!(folds.is_folded(at));
        let (lines, kinds) = doc(after);
        folds.sync(&lines, &kinds, 2);
        folds.at.iter().copied().collect()
    }

    #[test]
    fn a_heading_folds_to_the_next_of_its_level_or_higher() {
        let text = "## a\ntext\n### deeper\nmore\n## b\nx\n# c\nlast\n";
        assert_eq!(range(text, 0), Some(1..4));
        assert_eq!(range(text, 2), Some(3..4));
        assert_eq!(range(text, 4), Some(5..6));
        assert_eq!(range(text, 6), Some(7..9));
        assert_eq!(range(text, 1), None);
        assert_eq!(range(text, 99), None);
    }

    #[test]
    fn a_heading_with_nothing_under_it_folds_nothing() {
        assert_eq!(range("# a\n# b", 0), None);
        assert_eq!(range("# a\n\n  \n# b", 0), None);
        assert_eq!(range("# a\n\n", 0), None);
    }

    #[test]
    fn a_hash_in_code_does_not_end_a_heading() {
        assert_eq!(range("# a\n```\n# x\n```\ny\n# b", 0), Some(1..5));
    }

    #[test]
    fn an_item_folds_what_is_indented_under_it() {
        for text in ["- a\n  - b\n    - c\n- d", "1. a\n    - b\n        - c\n2. d"] {
            assert_eq!(range(text, 0), Some(1..3));
            assert_eq!(range(text, 1), Some(2..3));
            assert_eq!(range(text, 2), None);
            assert_eq!(range(text, 3), None);
        }
        assert_eq!(range("- a\n- b", 0), None);
    }

    #[test]
    fn blank_lines_are_inside_an_item_only_between_its_children() {
        assert_eq!(range("- a\n  b\n\n  c\n\n- d", 0), Some(1..4));
        assert_eq!(range("- a\n\n- d", 0), None);
    }

    #[test]
    fn an_indented_code_block_comes_whole() {
        assert_eq!(range("- a\n  ```\ncode\n\n  ```\n- b", 0), Some(1..5));
    }

    #[test]
    fn foldable_agrees_with_fold_range() {
        let (lines, kinds) = doc("# a\n\ntext\n## b\n## c\n- [ ] d\n\n\te\n- f\n  ```\n# g\n  ```\n> q\n---\n### h\n\n# i\n- j\n\n");
        for line in 0..=lines.len() {
            assert_eq!(foldable(&lines, &kinds, line), fold_range(&lines, &kinds, line).is_some(), "line {line}");
        }
    }

    #[test]
    fn a_fold_follows_lines_inserted_and_deleted_around_it() {
        let text = "x\n# a\nb";
        assert_eq!(synced(text, 1, "new\nx\n# a\nb"), [2]);
        assert_eq!(synced(text, 1, "# a\nb"), [0]);
        assert_eq!(synced(text, 1, "x\n# a\nb\nc"), [1]);
    }

    #[test]
    fn a_fold_stays_when_its_line_is_edited_in_place() {
        assert_eq!(synced("x\n# a\nb", 1, "x\n# ab\nb"), [1]);
    }

    #[test]
    fn a_fold_goes_with_its_line_or_its_children() {
        assert!(synced("x\n# a\nb", 1, "x\nb").is_empty());
        assert!(synced("- a\n  b\n- c", 0, "- a\n- c").is_empty());
    }

    #[test]
    fn a_deleted_fold_is_not_handed_to_what_follows() {
        assert!(synced("# a\nb\n# c\nd", 0, "# c\nd").is_empty());
        assert!(synced("- a\n  - k\n- c\n  - m", 0, "- c\n  - m").is_empty());
        assert!(synced("# a\n## b\nc", 0, "## b\nc").is_empty(), "only the heading's line");
    }

    #[test]
    fn a_fold_comes_back_to_its_line_after_an_undo() {
        let (before, before_kinds) = doc("# a\nb");
        let (after, after_kinds) = doc("new\n# a\nb");
        let mut folds = Folds::default();
        folds.toggle(&before, &before_kinds, 1, 0);
        folds.sync(&after, &after_kinds, 2);
        assert!(folds.is_folded(1));
        folds.sync(&before, &before_kinds, 3);
        assert!(folds.is_folded(0));
    }

    #[test]
    fn showing_a_line_opens_every_fold_around_it() {
        let (lines, kinds) = doc("# a\n## b\nc\n# d\ne");
        let mut folds = Folds::default();
        for line in [0, 1, 3] {
            folds.toggle(&lines, &kinds, 1, line);
        }
        assert_eq!(folds.hidden(&lines, &kinds), [false, true, true, false, true]);
        folds.show(&lines, &kinds, 2);
        assert!(!folds.is_folded(0) && !folds.is_folded(1));
        assert!(folds.is_folded(3));
    }

    #[test]
    fn the_revision_changes_only_when_the_folds_do() {
        let (lines, kinds) = doc("# a\nb");
        let mut folds = Folds::default();
        folds.toggle(&lines, &kinds, 1, 1);
        assert_eq!(folds.rev(), 0);
        folds.toggle(&lines, &kinds, 1, 0);
        assert_eq!(folds.rev(), 1);
        let (lines, kinds) = doc("# a\nbc");
        folds.sync(&lines, &kinds, 2);
        assert_eq!(folds.rev(), 1);
        folds.toggle(&lines, &kinds, 2, 0);
        assert_eq!(folds.rev(), 2);
        assert!(folds.is_empty());
    }
}
