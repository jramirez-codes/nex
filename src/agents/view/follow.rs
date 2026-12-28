//! The selection follows a moved note ([`AgentsPane::note_moved`]). A note's row is keyed by
//! its file, so the moved note's row is another one, in rows made before or after the app
//! says it moved.

use crate::agents::AgentsPane;
use crate::agents::model::AgentKey;
use crate::agents::view::rows::{NoteItem, Rows, note_key};
use crate::project_notes::Folder;

/// What is kept to carry the selection over a move.
#[derive(Default)]
pub(in crate::agents) struct Follow {
    /// The selected row's key and the one it is to become, until rows holding that are made.
    pending: Option<(AgentKey, AgentKey)>,
    /// A selection that the last rows made had lost, and the row it fell to: the move that
    /// took it may be told of after them.
    pub(super) fell: Option<(AgentKey, AgentKey)>,
    /// That fall put away a highlight that was showing: it comes back if the move is told of,
    /// unless a click or a jump came first.
    pub(super) fell_keyed: bool,
}

impl AgentsPane {
    /// The note `old` of `folder` was moved and is `new` now: if its row is selected, the
    /// selection goes with it, on the same card, and so does the keyboard's highlight if it
    /// was showing there.
    pub fn note_moved(&mut self, folder: &Folder, old: &str, new: &str) {
        let fell = self.view.follow.fell.take();
        let fell_keyed = std::mem::take(&mut self.view.follow.fell_keyed);
        let Some(rows) = self.view.rows.as_deref() else { return };
        let cards = rows.rows.iter().filter(|r| r.note.as_ref().is_some_and(|n| n.folder == *folder && matches!(n.item, NoteItem::Group { .. })));
        for card in cards {
            let from = note_key(card.agent.pane, folder, old);
            if self.selected == Some(from) || fell.is_some_and(|(was, to)| was == from && self.selected == Some(to)) {
                self.view.keyed |= fell_keyed && self.selected != Some(from);
                self.selected = Some(from);
                self.view.follow.pending = Some((from, note_key(card.agent.pane, folder, new)));
                return;
            }
        }
    }

    /// Selects the moved note's row once `rows` hold it: the outermost closed folder it is
    /// in, if it is in one. While they still hold the old row the selection stays on it; rows
    /// holding neither leave it to [`AgentsPane::fix_selection`].
    pub(super) fn follow_move(&mut self, rows: &Rows) {
        let Some((from, to)) = self.view.follow.pending else { return };
        let moved = rows.find(to);
        if self.selected != Some(from) || (moved.is_none() && rows.find(from).is_none()) {
            self.view.follow.pending = None;
            return;
        }
        let Some(mut stop) = moved else { return };
        let mut up = rows.rows[stop].parent;
        while let Some(at) = up {
            let row = &rows.rows[at];
            if let Some(note) = &row.note
                && let NoteItem::Folder { path, .. } = &note.item
                && self.folders_closed.contains(&(note.folder.clone(), path.clone()))
            {
                stop = at;
            }
            up = row.parent;
        }
        self.selected = Some(rows.rows[stop].key());
        self.view.reveal_selection = true;
        self.view.follow.pending = None;
    }
}
