//! The lines an agent changed: handed to the editor, which highlights them until they're read,
//! and told to the note's index once they are, so they aren't highlighted again here or in any
//! other nex. The index takes them by id, so telling it twice does no harm.

use std::io;
use std::time::Instant;

use nex_host::notes::FreshLine;

use crate::jobs::Job;
use crate::project_notes::pane::NotePane;
use crate::project_notes::pane::close::spawn_report;
use crate::project_notes::pane::save::RETRY_AFTER;
use crate::project_notes::pane::save::as_edited;
use crate::project_notes::store;

/// What has been read here that the index doesn't know yet, by id (`FreshLine::id`).
#[derive(Default)]
pub(super) struct Seen {
    /// Read, and still to be told.
    pub(super) waiting: Vec<u64>,
    /// What the running job tells.
    pub(super) telling: Vec<u64>,
    pub(super) job: Job<io::Result<()>>,
    /// When it's tried again after an error.
    pub(super) retry_at: Option<Instant>,
}

impl Seen {
    /// What `telling` holds wasn't told: again in a few seconds.
    fn try_again(&mut self) {
        let again = std::mem::take(&mut self.telling);
        self.waiting.splice(0..0, again);
        self.retry_at = Some(Instant::now() + RETRY_AFTER);
    }
}

impl NotePane {
    /// Highlight the lines the note, as just read, says an agent changed, while the editor
    /// holds the file's text (their numbers count its lines).
    pub(super) fn show_fresh(&mut self) {
        if self.note.is_none() || self.editor.text() != as_edited(&self.saved_text) {
            return;
        }
        let fresh = self.untold_fresh();
        self.editor.set_fresh(&fresh);
    }

    /// The lines the note says an agent changed, less those read here since: the index may
    /// not have heard of them when the note was read.
    pub(super) fn untold_fresh(&self) -> Vec<FreshLine> {
        let Some(note) = &self.note else { return Vec::new() };
        let told = |line: &FreshLine| self.seen.waiting.contains(&line.id) || self.seen.telling.contains(&line.id);
        note.fresh.iter().filter(|l| !told(l)).copied().collect()
    }

    /// Take the lines the editor says were read in this frame.
    pub(super) fn note_read(&mut self, ctx: &egui::Context) {
        let read = self.editor.take_read();
        if !read.is_empty() {
            self.seen.waiting.extend(read);
            ctx.request_repaint();
        }
    }

    /// Tell the index what was read, in the background; again a few seconds after an error, or
    /// after a job that ended without a result.
    pub(super) fn tell_seen(&mut self, ctx: &egui::Context) {
        match self.seen.job.poll() {
            Some(Ok(())) => {
                self.seen.telling.clear();
                // A re-read that began before this may still have them.
                self.writes += 1;
            }
            // Its nex-host doesn't know the request: it has nothing to forget either.
            Some(Err(e)) if e.kind() == io::ErrorKind::InvalidInput => self.seen.telling.clear(),
            Some(Err(_)) => self.seen.try_again(),
            None if !self.seen.telling.is_empty() && !self.seen.job.running() => self.seen.try_again(),
            None => {}
        }
        if self.seen.waiting.is_empty() || self.seen.job.running() {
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
        let ids = std::mem::take(&mut self.seen.waiting);
        self.seen.telling.clone_from(&ids);
        let folder = self.folder.clone();
        if !self.seen.job.start("nex-note-seen", ctx.clone(), move || store::seen(&folder, &ids)) {
            self.seen.try_again();
        }
    }

    /// The pane closes: tell the index what it hasn't heard yet, on a thread the app gives a
    /// moment when it quits. Tried once.
    pub(super) fn tell_seen_at_close(&mut self) {
        let mut ids = std::mem::take(&mut self.seen.waiting);
        ids.append(&mut self.seen.telling);
        ids.extend(self.editor.take_read());
        if !ids.is_empty() {
            let folder = self.folder.clone();
            spawn_report(move || {
                let _ = store::seen(&folder, &ids);
            });
        }
    }
}
