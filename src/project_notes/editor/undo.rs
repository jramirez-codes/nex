//! Undo and redo: a snapshot of the document and caret before each step.

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;

/// The most undo steps kept.
const UNDO_DEPTH: usize = 200;

/// The document and caret at one moment, for undo.
#[derive(Clone)]
pub(super) struct Snap {
    lines: Vec<String>,
    ids: Vec<u64>,
    caret: Pos,
    anchor: Option<Pos>,
    /// The folded lines' ids, for a step that may open a fold: undoing it folds them again.
    folds: Option<Vec<u64>>,
}

impl Editor {
    pub(super) fn snapshot(&self) -> Snap {
        Snap { lines: self.lines.clone(), ids: self.ids.clone(), caret: self.caret, anchor: self.anchor, folds: None }
    }

    pub(super) fn push_undo(&mut self, snap: Snap) {
        self.undo.push(snap);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(super) fn checkpoint(&mut self) {
        let snap = self.snapshot();
        self.push_undo(snap);
    }

    /// [`checkpoint`](Self::checkpoint), for a step whose undo folds again what is folded now.
    pub(super) fn checkpoint_folds(&mut self) {
        let snap = self.snapshot_folds();
        self.push_undo(snap);
    }

    fn snapshot_folds(&mut self) -> Snap {
        let folds = Some(self.folded_ids());
        Snap { folds, ..self.snapshot() }
    }

    /// The text changed under a step already recorded.
    pub(super) fn edited(&mut self) {
        self.changed = true;
        self.edits += 1;
        debug_assert_eq!(self.lines.len(), self.ids.len());
        self.reveal_caret = true;
        self.pref_x = None;
        self.fresh_edited();
    }

    fn restore(&mut self, s: Snap) {
        self.lines = s.lines;
        self.ids = s.ids;
        self.caret = s.caret;
        self.anchor = s.anchor;
        self.typing = false;
        self.fresh.undoing = true;
        self.edited();
        if let Some(folds) = s.folds {
            self.refold(&folds);
        }
    }

    pub(super) fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let now = if s.folds.is_some() { self.snapshot_folds() } else { self.snapshot() };
            self.redo.push(now);
            self.restore(s);
        }
    }

    pub(super) fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let now = if s.folds.is_some() { self.snapshot_folds() } else { self.snapshot() };
            self.undo.push(now);
            self.restore(s);
        }
    }
}
