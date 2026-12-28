//! The save cycle: when a save is due, the job that writes it, and what its end leaves the
//! pane with, someone else's change merged in included.

use crate::project_notes::pane::load::moved;
use std::io;
use std::time::{Duration, Instant};

use nex_host::notes::Saved;

use crate::project_notes::Note;
use crate::project_notes::editor::Editor;
use crate::project_notes::merge::began_from;
use crate::project_notes::pane::NotePane;
use crate::project_notes::store::{self, Folder};

/// How long after the last change the note is saved.
pub(super) const SAVE_AFTER: Duration = Duration::from_millis(600);

/// The wait before a failed save is tried again.
pub(super) const RETRY_AFTER: Duration = Duration::from_secs(5);

/// The wait after a save that was refused, its change merged in: short, or a writer that
/// writes more often than [`SAVE_AFTER`] would have every save refused.
pub(super) const AFTER_REFUSAL: Duration = Duration::from_millis(50);

/// How long after a file is found emptied it's looked at once more: a tool that writes by
/// truncating first leaves it so for a moment.
pub(super) const EMPTIED_WAIT: Duration = Duration::from_millis(300);

/// Whether the file, holding `theirs` now, was emptied: nothing but blanks where `was` had
/// more.
pub(super) fn emptied(theirs: &str, was: &str) -> bool {
    theirs.trim().is_empty() && !was.trim().is_empty()
}

/// Whether a save that may have been written was of nothing but blanks: a note found blank
/// may then be that save's own, older than what was typed since, and no file emptied.
pub(super) fn tried_blank(tried: &[String]) -> bool {
    tried.iter().any(|t| t.trim().is_empty())
}

/// The most texts of failed saves that are remembered.
const TRIED_MAX: usize = 4;

/// Remember `text` as one a save may have written though it failed: no doubles, and past
/// [`TRIED_MAX`] the first and the newest stay (once a host is gone, the first is the one
/// likely to have landed).
pub(super) fn remember_tried(tried: &mut Vec<String>, text: String) {
    if tried.first() == Some(&text) {
        return;
    }
    tried.retain(|t| *t != text);
    tried.push(text);
    if tried.len() > TRIED_MAX {
        tried.remove(1);
    }
}

/// What a save job did.
pub(super) enum Done {
    /// Written: the note, under its file name now, and the text the file holds (the store may
    /// add a heading when a new title renames the file).
    Written(Note, String),
    /// Not written: the file holds `text` now, not what the save was based on.
    Changed { text: String, note: Note },
    /// The file was renamed outside nex: it is `note`, holding `text`. Not written.
    Moved { text: String, note: Note },
    /// The file was gone: the text is a new note, `note`.
    Recreated(Note, String),
}

impl NotePane {
    /// Take the jobs that finished and start the save once the last change is 600 ms old. A
    /// finished save (or a new note's file, once made) returns `(old file, note)` for the
    /// library, the file's name now being the note's.
    pub fn poll(&mut self, ctx: &egui::Context) -> Option<(String, Note)> {
        let before = self.file.clone();
        let put = self.poll_jobs(ctx);
        if self.file != before && !before.is_empty() && !self.former.contains(&before) {
            self.former.push(before);
        }
        put
    }

    /// [`poll`](Self::poll), before a new file name is remembered.
    fn poll_jobs(&mut self, ctx: &egui::Context) -> Option<(String, Note)> {
        let mut put = None;
        if let Some(result) = self.load.poll() {
            put = self.loaded_from(result);
        }
        // A first read that couldn't be done is tried again.
        if !self.loaded
            && self.held.is_none()
            && !self.load.running()
            && let Some(at) = self.load_retry_at
        {
            let left = at.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.start_load();
            } else {
                ctx.request_repaint_after(left);
            }
        }
        if let Some(result) = self.save.poll() {
            put = self.saved(result);
        }
        if let Some((writes, found)) = self.reread.poll() {
            // A read that began before a save may hold older text than the save wrote.
            if writes == self.writes && self.loaded && !self.save.running() && self.held.is_none() {
                put = put.or(self.read_again(found));
            }
        }
        self.tell_seen(ctx);
        self.note_changes();
        // Nothing is written while an emptied file waits for its second look.
        if let Some(at) = self.emptied {
            let left = at.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                ctx.request_repaint_after(left);
            } else if !self.save.running() && !self.reread.running() && self.held.is_none() {
                self.start_reread();
            }
        } else if self.loaded
            && let Some(due) = self.due_at
        {
            let left = due.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                ctx.request_repaint_after(left);
            } else if !self.save.running() && self.held.is_none() {
                self.start_save(ctx);
            }
        }
        put
    }

    /// A save finished.
    pub(super) fn saved(&mut self, result: io::Result<Done>) -> Option<(String, Note)> {
        let saving = std::mem::take(&mut self.saving_text);
        let done = match result {
            Ok(done) => done,
            Err(e) => {
                remember_tried(&mut self.tried, saving);
                // Not again before a few seconds, then after the next change at the latest.
                self.error = Some(e.to_string());
                self.due_at = Some(Instant::now() + RETRY_AFTER);
                return None;
            }
        };
        self.error = None;
        self.remake_key = store::make_key();
        match done {
            Done::Written(note, disk) => Some(self.written(note, saving, disk)),
            Done::Recreated(note, disk) => {
                self.recreated_at = Some(Instant::now());
                Some(self.written(note, saving, disk))
            }
            Done::Changed { text, note } => {
                self.note = Some(note);
                self.refused_by(text);
                None
            }
            Done::Moved { text, note } => {
                let put = self.follow(note);
                self.refused_by(text);
                Some(put)
            }
        }
    }

    /// The save of `saving` ended well, and the file holds `disk`: that is what the next save
    /// is based on. Where the two differ, `disk` is merged into what the editor has by now.
    /// It can be the older of the two: a note made again is the one an earlier try made,
    /// whose answer was lost, with what an agent has written in it since.
    fn written(&mut self, note: Note, saving: String, disk: String) -> (String, Note) {
        let put = self.follow(note);
        self.refused = 0;
        if disk == saving || (emptied(&disk, &saving) && !tried_blank(&self.tried)) {
            self.saved_at = self.saving_at;
            self.saved_text = saving;
            self.tried.clear();
            self.wait_if_emptied(&disk);
        } else {
            remember_tried(&mut self.tried, saving.clone());
            if began_from(&self.saved_text, &self.tried, &disk) == saving {
                self.saved_at = self.saving_at;
            }
            self.take_theirs(disk);
        }
        put
    }

    /// A save wrote nothing, the file holding `theirs`: merge that and try again soon.
    fn refused_by(&mut self, theirs: String) {
        if self.wait_if_emptied(&theirs) {
            // What is typed stays unsaved until the second look.
            self.due_at = Some(Instant::now());
            return;
        }
        self.refused = self.refused.saturating_add(1);
        self.take_theirs(theirs);
        if self.due_at.is_some() {
            self.due_at = Some(Instant::now() + AFTER_REFUSAL);
        }
    }

    /// Whether `theirs`, just found in the file, is to be left alone for now: the file was
    /// emptied, and is looked at once more in [`EMPTIED_WAIT`]. Found so again then, it is a
    /// change like any other.
    pub(super) fn wait_if_emptied(&mut self, theirs: &str) -> bool {
        if !emptied(theirs, &self.saved_text) {
            self.emptied = None;
            return false;
        }
        let now = Instant::now();
        match self.emptied {
            Some(at) if now >= at => self.emptied = None,
            Some(_) => {}
            None => self.emptied = Some(now + EMPTIED_WAIT),
        }
        self.emptied.is_some()
    }

    /// Now the note is `note`, under its file name: `(old file, note)` for the library.
    fn follow(&mut self, note: Note) -> (String, Note) {
        let old = std::mem::replace(&mut self.file, note.file.clone());
        self.note = Some(note.clone());
        (old, note)
    }

    /// The file holds `theirs`, changed by someone else: put that and what was typed here
    /// into one text, which is saved like any change if the file doesn't hold it already.
    pub(super) fn take_theirs(&mut self, theirs: String) {
        let base = began_from(&self.saved_text, &self.tried, &theirs).to_string();
        let fresh = self.untold_fresh();
        self.editor.take_outside(&base, self.saved_at, &theirs, &fresh);
        self.saved_text = theirs;
        self.tried.clear();
        if self.editor.text() == as_edited(&self.saved_text) {
            self.due_at = None;
            self.saved_at = self.editor.edit_count();
            self.refused = 0;
        } else if self.due_at.is_none() {
            // Not at once: two windows with the note open would spin. Each refused save means
            // another writer's text went in, so this ends.
            self.due_at = Some(Instant::now() + SAVE_AFTER);
        }
    }

    pub(super) fn start_save(&mut self, ctx: &egui::Context) {
        if self.held.is_some() {
            // Once the move is done.
            self.due_at = Some(Instant::now());
            return;
        }
        self.due_at = None;
        let text = self.editor.text();
        if text == as_edited(&self.saved_text) {
            // A save that failed has nothing left to write: looking at the file goes on.
            if !self.tried.is_empty() {
                self.error = None;
            }
            self.refused = 0;
            return;
        }
        self.writes += 1;
        self.saving_at = self.editor.edit_count();
        self.saving_text = text.clone();
        let (dir, file, note, base, key) =
            (self.folder.clone(), self.file.clone(), self.note.clone(), self.saved_text.clone(), self.remake_key.clone());
        let started = self.save.start("nex-note-save", ctx.clone(), move || save_job(&dir, &file, note.as_ref(), &base, &text, &key));
        if !started {
            self.due_at = Some(Instant::now() + SAVE_AFTER);
        }
    }

    /// Note a change the editor made (typing, a key, a click on a checkbox).
    pub(super) fn note_changes(&mut self) {
        if self.editor.take_changed() {
            self.due_at = Some(Instant::now() + SAVE_AFTER);
        }
    }
}

/// The save, off the frame: write `text` over `base` in `file`; when the file is gone, look
/// for where it went, else make `text` a note again.
pub(super) fn save_job(dir: &Folder, file: &str, note: Option<&Note>, base: &str, text: &str, key: &str) -> io::Result<Done> {
    if !file.is_empty() {
        match store::save_over(dir, file, base, text) {
            // What it wrote, as written: a read now, outside the folder's lock, could take in
            // an agent's write since and make it the next save's base, overwriting it unseen.
            Ok(Saved::Written(note)) => return Ok(Done::Written(note, text.to_string())),
            Ok(Saved::Changed { text, note }) => return Ok(Done::Changed { text, note }),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    if let Some((text, note)) = moved(dir, note) {
        return Ok(Done::Moved { text, note });
    }
    let (note, disk) = store::remake(dir, text, key)?;
    Ok(Done::Recreated(note, disk))
}

/// `text` as the editor holds it once loaded, `\r\n` made `\n` (`Editor::as_loaded`):
/// what the editor's text is compared with. The file's own text (CRLF and all) stays the
/// base a save checks against, so opening and closing a CRLF note writes nothing.
pub(super) fn as_edited(text: &str) -> String {
    Editor::as_loaded(text)
}
