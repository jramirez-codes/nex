//! Letting go of a note that is being deleted, so that nothing the pane still has to write
//! makes it again.

use crate::jobs::Job;
use crate::project_notes::pane::close::CLOSE_WAIT_MORE;
use crate::project_notes::pane::copies::{copies_dir, write_copy};
use crate::project_notes::pane::save::{Done, as_edited};
use std::io;
use std::path::PathBuf;

use crate::project_notes::Note;
use crate::project_notes::pane::NotePane;

/// The save a pane of a note being deleted had running (see [`NotePane::doom`]).
pub struct Doomed {
    save: Job<io::Result<Done>>,
}

impl Doomed {
    /// Wait for that save, off the UI thread, as long as a closed pane's last write does:
    /// the note as it left it, under its name now (`None`: no save ran, or it wrote nothing).
    /// The outer error: it is still running, so nothing may be deleted yet (it could make
    /// the note again). The inner one: it failed.
    pub fn settle(&mut self) -> io::Result<io::Result<Option<Note>>> {
        if !self.save.running() {
            return Ok(Ok(None));
        }
        let done = self.save.wait(CLOSE_WAIT_MORE).ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "the note is still being saved"))?;
        Ok(done.map(|done| match done {
            Done::Written(note, _) | Done::Recreated(note, _) | Done::Moved { note, .. } => Some(note),
            Done::Changed { .. } => None,
        }))
    }
}

impl NotePane {
    /// The note was deleted: forget everything unsaved and anything still to write, so
    /// dropping the pane (which writes what's unsaved) writes nothing, not even a copy.
    pub fn discard(&mut self) {
        self.early.clear();
        self.due_at = None;
        self.conflict = None;
        self.saving_text.clear();
        self.saved_text.clear();
        self.file.clear();
        self.creating = false;
        // An unloaded pane's close writes only what was typed early, which is cleared.
        self.loaded = false;
    }

    /// The note is about to be deleted: keep what isn't in its file yet in a copy on this
    /// machine, in case the delete fails. `None` when there is nothing to keep.
    pub fn keep_unsaved(&self) -> io::Result<Option<PathBuf>> {
        let text = if !self.loaded {
            self.early_text()
        } else {
            let text = self.editor.text();
            (self.conflict.is_some() || text != as_edited(&self.saved_text)).then_some(text)
        };
        let Some(text) = text else { return Ok(None) };
        let dir = copies_dir().ok_or_else(|| io::Error::other("no folder for copies"))?;
        write_copy(&dir, &text).map(Some)
    }

    /// The note is being deleted: [`discard`](Self::discard) the pane and hand over its
    /// running save, which the delete has to wait for. The save's result never reaches the
    /// pane, and no other save starts.
    pub fn doom(&mut self) -> Doomed {
        let save = std::mem::take(&mut self.save);
        self.discard();
        Doomed { save }
    }
}
