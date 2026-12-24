//! The folds and the caret: a fold opens rather than hide the caret or a changed line, and the caret
//! passes over what is folded. (What folds, and keeping track of it, is `model::fold`.)

use std::ops::Range;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, LineKind, Pos, fold};

impl Editor {
    /// Bring the folds up to the text as it is now (an edit may have come since the last layout),
    /// and open those that hide the caret, or a whole selection: typing would change text out of
    /// sight. A selection that is partly in sight (everything, say) leaves them.
    pub(super) fn settle_folds(&mut self, kinds: &[LineKind]) {
        if self.folds.is_empty() {
            return;
        }
        self.folds.sync(&self.lines, kinds, &self.ids, self.edits);
        let Some((a, b)) = self.selection() else { return self.folds.show(&self.lines, kinds, self.caret.line) };
        if self.folds.hidden(&self.lines, kinds)[a.line..=b.line].iter().all(|h| *h) {
            self.folds.show(&self.lines, kinds, a.line);
            self.folds.show(&self.lines, kinds, b.line);
        }
    }

    /// Open what hides any of `lines`: they were just put in, or are about to change.
    pub(super) fn show_lines(&mut self, lines: Range<usize>) {
        if self.folds.is_empty() {
            return;
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        loop {
            let hidden = self.folds.hidden(&self.lines, &kinds);
            let Some(line) = lines.clone().find(|l| hidden[*l]) else { break };
            self.folds.show(&self.lines, &kinds, line);
        }
    }

    /// The ids of the folded lines, for [`refold`](Self::refold).
    pub(super) fn folded_ids(&mut self) -> Vec<u64> {
        if self.folds.is_empty() {
            return Vec::new();
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        (0..self.lines.len()).filter(|l| self.folds.is_folded(*l)).map(|l| self.ids[l]).collect()
    }

    /// Fold the lines with these ids again, those still there that aren't folded.
    pub(super) fn refold(&mut self, ids: &[u64]) {
        if ids.is_empty() {
            return;
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        for line in 0..self.lines.len() {
            if ids.contains(&self.ids[line]) && !self.folds.is_folded(line) {
                self.folds.toggle(&self.lines, &kinds, &self.ids, self.edits, line);
            }
        }
    }

    /// Which lines the folds hide, opening none for the caret.
    pub(super) fn folded_away(&mut self) -> Vec<bool> {
        if self.folds.is_empty() {
            return vec![false; self.lines.len()];
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        self.folds.hidden(&self.lines, &kinds)
    }

    /// Which lines the folds hide now.
    pub(super) fn hidden_lines(&mut self) -> Vec<bool> {
        if self.folds.is_empty() {
            return vec![false; self.lines.len()];
        }
        let kinds = model::classify(&self.lines);
        self.settle_folds(&kinds);
        self.folds.hidden(&self.lines, &kinds)
    }

    /// `pos`, or, folded away, the end of the line in sight before it.
    pub(super) fn in_sight(&mut self, pos: Pos) -> Pos {
        if self.folds.is_empty() {
            return pos;
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        let hidden = self.folds.hidden(&self.lines, &kinds);
        if !hidden[pos.line] {
            return pos;
        }
        let line = hidden[..pos.line].iter().rposition(|h| !h).unwrap_or(0);
        Pos::new(line, model::line_len(&self.lines, line))
    }

    /// The line after `line` (or before it), past what is folded.
    pub(super) fn line_beside(&mut self, line: usize, after: bool) -> Option<usize> {
        let hidden = self.hidden_lines();
        let shown = |l: &usize| !hidden[*l];
        if after { (line + 1..self.lines.len()).find(shown) } else { (0..line).rev().find(shown) }
    }

    /// Fold or unfold `line`. A caret in what folds goes to the end of `line`.
    pub(super) fn toggle_fold(&mut self, line: usize) {
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        self.folds.toggle(&self.lines, &kinds, &self.ids, self.edits, line);
        let inside = |p: Pos| fold::fold_range(&self.lines, &kinds, line).is_some_and(|r| r.contains(&p.line));
        if self.folds.is_folded(line) && (inside(self.caret) || self.anchor.is_some_and(inside)) {
            self.move_to(Pos::new(line, model::line_len(&self.lines, line)), false);
        }
    }
}
