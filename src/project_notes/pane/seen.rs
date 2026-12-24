//! The lines an agent changed: handed to the editor, which highlights them until they're read,
//! and told to the note's index once they are, so they aren't highlighted again here or in any
//! other nex.

use std::io;
use std::time::Instant;

use nex_host::notes::FreshLine;

use crate::jobs::Job;
use crate::project_notes::pane::NotePane;
use crate::project_notes::pane::save::RETRY_AFTER;
use crate::project_notes::store;

/// What has been read here that the index doesn't know yet.
#[derive(Default)]
pub(super) struct Seen {
    /// Read, and still to be told.
    pub(super) waiting: Vec<FreshLine>,
    /// What the running job tells.
    pub(super) telling: Vec<FreshLine>,
    pub(super) job: Job<io::Result<()>>,
    /// When it's tried again after an error.
    pub(super) retry_at: Option<Instant>,
}

impl NotePane {
    /// Highlight the lines the note, as just read, says an agent changed. One read here since is
    /// left out: the index may not have heard of it when the note was read.
    pub(super) fn show_fresh(&mut self) {
        let Some(note) = &self.note else { return };
        let told = |line: &FreshLine| self.seen.waiting.iter().chain(&self.seen.telling).any(|s| s.hash == line.hash);
        let fresh: Vec<FreshLine> = note.fresh.iter().filter(|l| !told(l)).copied().collect();
        self.editor.set_fresh(&fresh);
    }

    /// Take the lines the editor says were read in this frame.
    pub(super) fn note_read(&mut self, ctx: &egui::Context) {
        let read = self.editor.take_read();
        if !read.is_empty() {
            self.seen.waiting.extend(read);
            ctx.request_repaint();
        }
    }

    /// Tell the index what was read, in the background; again a few seconds after an error. Not
    /// while a save runs, which may be giving the file another name.
    pub(super) fn tell_seen(&mut self, ctx: &egui::Context) {
        match self.seen.job.poll() {
            Some(Ok(())) => {
                self.seen.telling.clear();
                // A re-read that began before this may still have them.
                self.writes += 1;
            }
            // Its nex-host doesn't know the request: it has nothing to forget either.
            Some(Err(e)) if e.kind() == io::ErrorKind::InvalidInput => self.seen.telling.clear(),
            Some(Err(_)) => {
                let again = std::mem::take(&mut self.seen.telling);
                self.seen.waiting.splice(0..0, again);
                self.seen.retry_at = Some(Instant::now() + RETRY_AFTER);
            }
            None => {}
        }
        if self.seen.waiting.is_empty() || self.seen.job.running() || self.save.running() || self.file.is_empty() {
            return;
        }
        if let Some(at) = self.seen.retry_at {
            let left = at.saturating_duration_since(Instant::now());
            if !left.is_zero() {
                ctx.request_repaint_after(left);
                return;
            }
        }
        self.seen.retry_at = None;
        let lines = std::mem::take(&mut self.seen.waiting);
        self.seen.telling.clone_from(&lines);
        let (folder, file) = (self.folder.clone(), self.file.clone());
        self.seen.job.start("nex-note-seen", ctx.clone(), move || store::seen(&folder, &file, &lines));
    }
}
