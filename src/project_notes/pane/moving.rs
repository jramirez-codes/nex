//! A note pane while its note is moved to another folder: it starts no save and no read
//! until the move is done, then follows the note.

use nex_host::notes::Note;

use super::NotePane;

impl NotePane {
    /// The note is about to be moved: no new save or re-read starts until
    /// [`release`](Self::release). Typing goes on as ever, and is saved then.
    pub fn hold(&mut self) {
        self.held = true;
    }

    /// Whether nothing is reading or writing the note's file.
    pub fn settled(&self) -> bool {
        !self.load.running() && !self.save.running() && !self.reread.running()
    }

    /// Let go after a move: `moved` is the note where it is now (`None`: it stayed), which
    /// the next save writes to.
    pub fn release(&mut self, moved: Option<&Note>) {
        self.held = false;
        let Some(note) = moved else { return };
        let old = std::mem::replace(&mut self.file, note.file.clone());
        if old != self.file && !old.is_empty() && !self.former.contains(&old) {
            self.former.push(old);
        }
        self.note = Some(note.clone());
        // A read begun before the move is of the old place.
        self.writes += 1;
    }

    /// The note's metadata as last listed or saved.
    pub fn note(&self) -> Option<&Note> {
        self.note.as_ref()
    }
}
