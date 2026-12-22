//! Folding, as in Obsidian: a heading folds what follows it up to the next heading of its level
//! or higher, a list item what is indented under it. [`Folds`] keeps which lines are folded
//! while the text changes around them.

use std::collections::BTreeSet;
use std::ops::Range;

use crate::project_notes::editor::model::LineKind;

/// The lines folding `line` would hide, or `None` when it has nothing to fold.
pub fn fold_range(lines: &[String], kinds: &[LineKind], line: usize) -> Option<Range<usize>> {
    let _ = (lines, kinds, line);
    None
}

/// Whether `line` has something to fold (what [`fold_range`] answers, without finding the end).
pub fn foldable(lines: &[String], kinds: &[LineKind], line: usize) -> bool {
    let _ = (lines, kinds, line);
    false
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
        let _ = (lines, kinds, edits, line, &self.lines, self.edits);
    }

    /// Follow the text to `edits`: a fold stays with its line as lines come and go above it, and
    /// goes when its line was deleted or has nothing to fold any more.
    pub fn sync(&mut self, lines: &[String], kinds: &[LineKind], edits: u64) {
        let _ = (lines, kinds, edits);
    }

    /// Unfold whatever hides `line`.
    pub fn show(&mut self, lines: &[String], kinds: &[LineKind], line: usize) {
        let _ = (lines, kinds, line);
    }

    /// Which lines are hidden, by line.
    pub fn hidden(&self, lines: &[String], kinds: &[LineKind]) -> Vec<bool> {
        let _ = kinds;
        vec![false; lines.len()]
    }
}
