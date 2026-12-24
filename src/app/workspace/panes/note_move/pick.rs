//! What the dialog would move the note to: a folder of its list, or the name typed for a new
//! one. A tap or an arrow key picks; Move or Enter confirms.

use nex_host::notes;

use crate::app::workspace::panes::note_move::dialog::NoteMove;

/// The destination picked.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) enum Pick {
    /// A folder of the list (empty: the notes folder's top).
    Folder(String),
    /// The new folder typed in the field.
    Field,
}

impl NoteMove {
    /// Whether the field holds a name.
    pub(super) fn named(&self) -> bool {
        !self.name.trim().is_empty()
    }

    /// Whether Move can be pressed: something is picked, and not known to be unusable.
    pub(super) fn ready(&self) -> bool {
        self.pick.is_some() && self.error.is_none()
    }

    /// Pick `pick`: an error said of the last one goes.
    pub(super) fn choose(&mut self, pick: Pick) {
        self.pick = Some(pick);
        self.error = None;
    }

    /// The field's text changed: a name in it is the pick, and one taken out no longer is.
    pub(super) fn typed(&mut self) {
        self.error = None;
        if self.named() {
            self.pick = Some(Pick::Field);
        } else if self.pick == Some(Pick::Field) {
            self.pick = None;
        }
    }

    /// An arrow key: the next pick, `down` or up, among `folders` but the `current` one, then
    /// the field when it holds a name. It stops at either end; with nothing picked it starts
    /// at the end it comes from.
    pub(super) fn step(&mut self, folders: &[String], current: &str, down: bool) {
        let mut all: Vec<Pick> = folders.iter().filter(|f| *f != current).cloned().map(Pick::Folder).collect();
        if self.named() {
            all.push(Pick::Field);
        }
        let Some(last) = all.len().checked_sub(1) else { return };
        let at = self.pick.as_ref().and_then(|p| all.iter().position(|a| a == p));
        let next = match (at, down) {
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
            (None, true) => 0,
            (None, false) => last,
        };
        if at != Some(next) {
            self.choose(all.swap_remove(next));
        }
        // Also when it stays at an end: it may be scrolled away.
        self.reveal = true;
    }

    /// Drop a folder picked that is no longer in `folders`, or is the `current` one now: the
    /// list changes as notes come and go elsewhere.
    pub(super) fn keep_offered(&mut self, folders: &[String], current: &str) {
        if matches!(&self.pick, Some(Pick::Folder(f)) if f == current || !folders.contains(f)) {
            self.pick = None;
        }
    }

    /// Move or Enter: the folder to move to. `None` when nothing is picked, or the name typed
    /// can't be used, which `error` then says.
    pub(super) fn confirm(&mut self) -> Option<String> {
        let to = match self.pick.as_ref()? {
            Pick::Folder(folder) => return Some(folder.clone()),
            Pick::Field => notes::clean_folder(&self.name),
        };
        match to {
            Ok(to) if to.is_empty() => self.error = Some("Type a folder's name".to_string()),
            Ok(to) => return Some(to),
            Err(e) => self.error = Some(e.to_string()),
        }
        None
    }
}
