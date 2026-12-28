//! Undo and redo: a snapshot of the document and caret before each step. A step recorded before
//! someone else changed the note gets that change when it is restored (see `outside`), so undo
//! takes back only what the user did.

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::outside::{Caught, Press};

/// The most undo steps kept.
const UNDO_DEPTH: usize = 200;

/// The document and caret at one moment, for undo.
#[derive(Clone)]
pub(super) struct Snap {
    pub(super) lines: Vec<String>,
    pub(super) ids: Vec<u64>,
    pub(super) caret: Pos,
    pub(super) anchor: Option<Pos>,
    /// The edit count when this was the text.
    pub(super) at: u64,
    /// How many outside changes (see `outside`) this text already has.
    pub(super) outside: u64,
    /// The folded lines' ids, for a step that may open a fold: undoing it folds them again.
    folds: Option<Vec<u64>>,
}

impl Editor {
    pub(super) fn snapshot(&self) -> Snap {
        Snap {
            lines: self.lines.clone(),
            ids: self.ids.clone(),
            caret: self.caret,
            anchor: self.anchor,
            at: self.edits,
            outside: self.outsides.count,
            folds: None,
        }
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
        if let Some((s, now)) = self.step(false) {
            self.redo.push(now);
            self.restore(s);
        }
    }

    pub(super) fn redo(&mut self) {
        if let Some((s, now)) = self.step(true) {
            self.undo.push(now);
            self.restore(s);
        }
    }

    /// The next step to undo (or redo), brought up to the outside changes, and the snapshot of
    /// the text it replaces.
    fn step(&mut self, redo: bool) -> Option<(Snap, Snap)> {
        let mut press = Press::default();
        loop {
            // The steps passed over had nothing to do; the rest wait for the next press.
            if press.spent() {
                return None;
            }
            let mut s = if redo { self.redo.pop() } else { self.undo.pop() }?;
            let before = s.clone();
            // One that an outside change has made the text on screen would do nothing, unless
            // it got there by giving up words that are nowhere else.
            let caught = self.catch_up(&mut s, redo, true, &mut press);
            if caught == Caught::Equal || caught == Caught::Changed && s.lines == self.lines {
                if !self.holds_unseen(&before) {
                    press.equal();
                    continue;
                }
                s = before;
                self.catch_up(&mut s, true, false, &mut press);
                if s.lines == self.lines {
                    continue;
                }
            }
            let now = if s.folds.is_some() { self.snapshot_folds() } else { self.snapshot() };
            return Some((s, now));
        }
    }
}
