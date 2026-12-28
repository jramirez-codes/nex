//! What a closing note pane still has to write: at once, or on a `nex-note-close` thread that
//! the app waits for when it quits.

use crate::project_notes::merge::{began_from, merge_texts};
use crate::project_notes::pane::copies::{copies_dir, new_title, write_copy};
use crate::project_notes::pane::save::{Done, EMPTIED_WAIT, as_edited, emptied, remember_tried, tried_blank};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nex_host::notes::{Note, Saved};

use crate::project_notes::pane::moving::Claim;
use crate::project_notes::pane::{Handover, NotePane};
use crate::project_notes::store::{self, Folder, Identity};

/// The longest a closing pane waits for a save that's running.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// How much longer a closed pane's last write waits for a slow save, off the UI thread.
pub(super) const CLOSE_WAIT_MORE: Duration = Duration::from_secs(60);

/// The most times a closing pane's write is refused, the file's new text merged in, before
/// the text becomes a note of its own.
const MERGE_TRIES: usize = 8;

/// How often the wait for close threads looks at them again.
const CLOSE_POLL: Duration = Duration::from_millis(20);
/// What closes that couldn't write their text said, for the app to show.
static CLOSE_REPORTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The threads that finish closing panes (`nex-note-close`), for the app to wait for on quit.
pub(super) static CLOSES: Mutex<Vec<(Folder, JoinHandle<()>)>> = Mutex::new(Vec::new());

/// What closing panes said since the last call: each a line for a toast.
pub fn take_close_reports() -> Vec<String> {
    std::mem::take(&mut *CLOSE_REPORTS.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The longest the app's quit waits for [`REPORTS`].
const REPORT_WAIT: Duration = Duration::from_millis(1500);

/// The threads that tell the index what was read in panes closed since. Nothing is lost with
/// one but a highlight that shows again, so quitting waits only a moment for them, and nothing
/// else does.
static REPORTS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// Run `work`, which tells the index what was read, on a thread of its own.
pub(super) fn spawn_report(work: impl FnOnce() + Send + 'static) {
    let Ok(handle) = std::thread::Builder::new().name("nex-note-seen".into()).spawn(work) else { return };
    let mut reports = REPORTS.lock().unwrap_or_else(PoisonError::into_inner);
    reports.retain(|h| !h.is_finished());
    reports.push(handle);
}

/// Wait until every close thread has finished, or `limit` has passed: for the app's quit,
/// after it dropped its note panes.
pub fn finish_closes(limit: Duration) {
    let end = Instant::now() + limit;
    let reports_end = end.min(Instant::now() + REPORT_WAIT);
    loop {
        let (done, left) = {
            let mut closes = CLOSES.lock().unwrap_or_else(PoisonError::into_inner);
            let (done, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *closes).into_iter().partition(|(_, h)| h.is_finished());
            *closes = rest;
            (done, closes.len())
        };
        for (_, handle) in done {
            let _ = handle.join();
        }
        let telling = Instant::now() < reports_end && REPORTS.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|h| !h.is_finished());
        if (left == 0 && !telling) || Instant::now() >= end {
            return;
        }
        std::thread::sleep(CLOSE_POLL);
    }
}

/// Wait until no closed pane is still writing into `folder`, or `limit` has passed (`false`):
/// for a delete there, which such a write would undo by making the note again. Off the UI
/// thread.
pub fn wait_closes(folder: &Folder, limit: Duration) -> bool {
    let end = Instant::now() + limit;
    loop {
        let writing = CLOSES.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|(f, h)| f == folder && !h.is_finished());
        if !writing || Instant::now() >= end {
            return !writing;
        }
        std::thread::sleep(CLOSE_POLL);
    }
}

/// Run `work` on a `nex-note-close` thread that [`finish_closes`] waits for.
pub(super) fn spawn_close(folder: Folder, work: impl FnOnce() + Send + 'static) {
    let Ok(handle) = std::thread::Builder::new().name("nex-note-close".into()).spawn(work) else { return };
    let mut closes = CLOSES.lock().unwrap_or_else(PoisonError::into_inner);
    closes.retain(|(_, h)| !h.is_finished());
    closes.push((folder, handle));
}

/// What a closing note pane still has to write, once its running save (if any) is done.
pub(super) struct Close {
    pub(super) dir: Folder,
    pub(super) file: String,
    pub(super) saved_text: String,
    pub(super) saving_text: String,
    /// The editor's text.
    pub(super) text: String,
    /// The text goes into a note of its own: it was typed into a pane that never loaded.
    pub(super) apart: bool,
    /// Texts of saves that may have been written all the same (see `NotePane::tried`).
    pub(super) tried: Vec<String>,
    /// A copy of `text` already kept on this machine (see [`Close::copy_first`]): removed once
    /// the text is written where it belongs, else the copy the report names.
    pub(super) copy: Option<PathBuf>,
    /// The key of the make that writes `text` as a note of its own, the same on every try.
    pub(super) make_key: String,
    /// The note as the pane last knew it, to find it by if its file is gone.
    pub(super) note: Option<Note>,
    /// Set when the note was being moved as the pane closed.
    pub(super) hand: Option<Hand>,
}

/// How a closing pane's last write stands to the move of its note (see [`Handover`]).
pub(super) enum Hand {
    /// It writes first, and the move waits.
    First(Claim),
    /// It waits for the move.
    After(Handover),
}

/// How a write over the note's file went.
pub(super) enum Put {
    Written,
    /// The file holds this text now, which the write wasn't based on.
    Changed(String),
    Gone,
    Refused,
    /// The host stopped answering: the text may be there or not.
    Unknown,
}

/// Whether `e` says the host didn't answer, not what became of the request.
fn is_lost(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::NotConnected | io::ErrorKind::TimedOut)
}

impl Close {
    /// Write what's unsaved, given how the running save ended (`None`: none ran, or its end
    /// never came). Ours goes over the file's text only where that is still what was read;
    /// where it holds something else, the two are merged and that is written.
    pub(super) fn write(self, done: Option<io::Result<Done>>) {
        self.write_in(done, copies_dir().as_deref());
    }

    /// For a note on another machine, or one whose move is waited for, before its last write
    /// goes to a thread: keep the text on this machine first (in `copies`), when it has anything
    /// unsaved, so quitting while the host doesn't answer or the move goes on (that thread is
    /// waited for only so long) loses nothing. The copy is removed once the text is written
    /// where it belongs. A small local write.
    pub(super) fn copy_first(&mut self, copies: Option<&Path>) {
        let quick = self.dir.is_local() && !matches!(self.hand, Some(Hand::After(_)));
        if !quick {
            self.copy_now(copies);
        }
    }

    /// [`copy_first`](Self::copy_first), whatever the note: for a write that has to wait.
    fn copy_now(&mut self, copies: Option<&Path>) {
        if self.copy.is_none() && self.text != as_edited(&self.saved_text) {
            self.copy = copies.and_then(|dir| write_copy(dir, &self.text).ok());
        }
    }

    /// Whether the write, after a save that ended as `done`, would find the file emptied and
    /// wait for it: no thing for a frame. A small local read.
    fn finds_emptied(&self, done: Option<&io::Result<Done>>) -> bool {
        match done {
            Some(Ok(Done::Changed { text, .. } | Done::Moved { text, .. })) => emptied(text, &self.saved_text),
            Some(_) => false,
            None => {
                self.text != as_edited(&self.saved_text) && store::read(&self.dir, &self.file).is_ok_and(|(text, _)| emptied(&text, &self.saved_text))
            }
        }
    }

    /// The text is where it belongs: the copy kept first isn't needed.
    fn drop_copy(&mut self) {
        if let Some(path) = self.copy.take() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// [`write`](Self::write), with the folder where a copy goes when nothing else can take
    /// the text.
    pub(super) fn write_in(mut self, done: Option<io::Result<Done>>, copies: Option<&Path>) {
        let hand = self.hand.take();
        self.put_text(done, copies, hand.as_ref());
        // The move takes the note as this write left it: looked at now, as the file time is
        // all that says which a note nothing recorded is.
        if let Some(Hand::First(claim)) = hand {
            let note = store::read(&self.dir, &self.file).ok().and_then(|(_, note)| note);
            claim.left(note.map(|n| (self.file.clone(), Identity::of(&n))));
        }
    }

    fn put_text(&mut self, done: Option<io::Result<Done>>, copies: Option<&Path>, hand: Option<&Hand>) {
        let saving = std::mem::take(&mut self.saving_text);
        match done {
            Some(Ok(Done::Written(note, disk) | Done::Recreated(note, disk))) => {
                self.file.clone_from(&note.file);
                self.note = Some(note);
                // `disk` can be older than `saving`: the note an earlier try made (see
                // `NotePane::written`).
                if disk == saving {
                    self.saved_text = disk;
                    self.tried.clear();
                } else if emptied(&disk, &saving) && !tried_blank(&self.tried) {
                    self.saved_text = saving;
                    self.tried.clear();
                    self.take_theirs(disk);
                } else {
                    remember_tried(&mut self.tried, saving);
                    self.take_theirs(disk);
                }
            }
            Some(Ok(Done::Moved { text, note } | Done::Changed { text, note })) => {
                self.file.clone_from(&note.file);
                self.note = Some(note);
                self.take_theirs(text);
            }
            // It failed, or never ended: it may have written all the same.
            Some(Err(_)) => remember_tried(&mut self.tried, saving),
            None if !saving.is_empty() => remember_tried(&mut self.tried, saving),
            None => {}
        }
        if self.text == as_edited(&self.saved_text) {
            self.drop_copy();
            return;
        }
        if let Some(Hand::After(handover)) = hand
            && let Some(file) = handover.moved_to(CLOSE_WAIT_MORE)
        {
            self.file = file;
        }
        let mut refused = false;
        if !self.apart && !self.file.is_empty() {
            let put = self.put_merged(|close| match close.put_over() {
                // It may only have been moved or renamed.
                Put::Gone => close.put_where_it_went(),
                put => put,
            });
            match put {
                Put::Written => {
                    self.drop_copy();
                    return;
                }
                Put::Unknown => {
                    self.keep_copy(copies);
                    return;
                }
                Put::Changed(_) => refused = true,
                // The text becomes a note of its own.
                Put::Gone | Put::Refused => {}
            }
        }
        let beside = self.apart || refused;
        match store::remake(&self.dir, &copy_body(&self.text, beside), &self.make_key) {
            Ok((note, _)) => {
                // A copy beside a changed note leaves that one the pane's.
                if !beside {
                    self.file = note.file;
                }
                self.drop_copy();
            }
            Err(_) => self.keep_copy(copies),
        }
    }

    /// The file holds `theirs`: merge it into the text, which is based on it from here. A file
    /// found emptied is read once more after [`EMPTIED_WAIT`] first; this thread waits.
    fn take_theirs(&mut self, mut theirs: String) {
        if emptied(&theirs, &self.saved_text) {
            std::thread::sleep(EMPTIED_WAIT);
            // One that can't be read now is left to the write to find out about.
            let Ok((now, _)) = store::read(&self.dir, &self.file) else { return };
            theirs = now;
        }
        let base = began_from(&self.saved_text, &self.tried, &theirs);
        self.text = merge_texts(base, &self.text, &theirs);
        self.saved_text = theirs;
        self.tried.clear();
    }

    /// Write with `put`, merging in what the file holds instead each time it has changed, at
    /// most [`MERGE_TRIES`] times; `Changed` when every one was refused.
    pub(super) fn put_merged(&mut self, mut put: impl FnMut(&mut Close) -> Put) -> Put {
        let mut last = Put::Refused;
        for _ in 0..MERGE_TRIES {
            match put(self) {
                Put::Changed(theirs) => {
                    last = Put::Changed(theirs.clone());
                    self.take_theirs(theirs);
                    if self.text == as_edited(&self.saved_text) {
                        return Put::Written;
                    }
                }
                end => return end,
            }
        }
        last
    }

    /// Write the text over the note's file, while that holds what was last read.
    fn put_over(&mut self) -> Put {
        let save = || store::save_over(&self.dir, &self.file, &self.saved_text, &self.text);
        match save() {
            Ok(Saved::Written(_)) => Put::Written,
            Ok(Saved::Changed { text, .. }) => Put::Changed(text),
            // The write may have happened all the same (a host whose answer was lost or
            // late): look before writing the same text again.
            Err(e) if is_lost(&e) => match store::read(&self.dir, &self.file) {
                Ok((text, _)) if as_edited(&text) == self.text => Put::Written,
                // Untouched: the write never landed. Once more over it.
                Ok((text, _)) if text == self.saved_text => match save() {
                    Ok(Saved::Written(_)) => Put::Written,
                    Ok(Saved::Changed { text, .. }) => {
                        // The lost one may have landed late.
                        remember_tried(&mut self.tried, self.text.clone());
                        Put::Changed(text)
                    }
                    Err(_) => Put::Unknown,
                },
                Ok((text, _)) => {
                    // Ours may be under the other writer's change.
                    remember_tried(&mut self.tried, self.text.clone());
                    Put::Changed(text)
                }
                Err(_) => Put::Unknown,
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Put::Gone,
            Err(_) => Put::Refused,
        }
    }

    /// [`put_over`](Self::put_over) wherever the note is now that its file is gone, with the
    /// text found there merged in first.
    fn put_where_it_went(&mut self) -> Put {
        let Some(old) = &self.note else { return Put::Gone };
        match store::find_moved(&self.dir, old) {
            Ok(Some((note, text))) => {
                self.file = note.file;
                if text != self.saved_text {
                    self.take_theirs(text);
                    if self.text == as_edited(&self.saved_text) {
                        return Put::Written;
                    }
                }
                self.put_over()
            }
            Err(e) if is_lost(&e) => Put::Unknown,
            _ => Put::Gone,
        }
    }

    /// The text couldn't be written to its folder: keep it in a file of its own in `copies`
    /// and say so (see [`take_close_reports`]).
    fn keep_copy(&self, copies: Option<&Path>) {
        let title = new_title(&self.text);
        let label = self.dir.label();
        let kept = match &self.copy {
            Some(path) => Ok(path.clone()),
            None => copies.ok_or_else(|| io::Error::other("no folder for copies")).and_then(|dir| write_copy(dir, &self.text)),
        };
        let report = match kept {
            Ok(path) => format!("Couldn't save \u{201c}{title}\u{201d} to {label}: a copy is in {}", path.display()),
            Err(e) => format!("Couldn't save \u{201c}{title}\u{201d} to {label}: {e}"),
        };
        CLOSE_REPORTS.lock().unwrap_or_else(PoisonError::into_inner).push(report);
    }
}

impl NotePane {
    /// What a pane that never loaded still has to write: [`early_text`](Self::early_text),
    /// as a note of its own.
    pub(super) fn early_close(&mut self) -> Option<Close> {
        let text = self.early_text();
        self.early.clear();
        text.map(|text| Close {
            dir: self.folder.clone(),
            file: String::new(),
            saved_text: String::new(),
            saving_text: String::new(),
            text,
            apart: true,
            tried: Vec::new(),
            copy: None,
            make_key: store::make_key(),
            note: None,
            hand: None,
        })
    }
}

impl Drop for NotePane {
    /// Closing a pane with unsaved changes writes them now: a small local write, and the
    /// only one a frame waits for. A save still running is waited for (2 s) so the text goes
    /// to the file name that save gave the note. A note on another machine never writes on
    /// the frame (that is a round trip): its close goes to a thread of its own, which waits for
    /// a running save and then writes. A file that changed is merged with the text and written
    /// (see [`Close::write`]). Whatever can't be written over it (it keeps changing, it's gone,
    /// the write is refused) is written as a note of its own: typed text is never dropped.
    /// Text typed into a pane whose note never loaded is written the same way (as a copy,
    /// on a thread of its own, local or not). A note on another machine, or being moved, with anything unsaved
    /// is first kept on this machine (`unsaved-notes` in nex's state folder; a small local
    /// write), and that copy is removed once the host has the text: quitting while the host
    /// doesn't answer loses nothing.
    fn drop(&mut self) {
        self.tell_seen_at_close();
        if !self.loaded {
            if let Some(mut close) = self.early_close() {
                close.copy_first(copies_dir().as_deref());
                spawn_close(self.folder.clone(), move || close.write(None));
            }
            return;
        }
        self.note_changes();
        let mut close = Close {
            dir: self.folder.clone(),
            file: std::mem::take(&mut self.file),
            saved_text: std::mem::take(&mut self.saved_text),
            saving_text: std::mem::take(&mut self.saving_text),
            text: self.editor.text(),
            apart: false,
            tried: std::mem::take(&mut self.tried),
            copy: None,
            make_key: store::make_key(),
            note: self.note.take(),
            hand: self.held.take().map(|handover| match handover.claim() {
                Some(claim) => Hand::First(claim),
                None => Hand::After(handover),
            }),
        };
        let remote = !self.folder.is_local();
        // Waiting for a move is no thing for a frame.
        let mut frame = !remote && !matches!(close.hand, Some(Hand::After(_)));
        close.copy_first(copies_dir().as_deref());
        let mut done = None;
        if frame && self.save.running() {
            done = self.save.wait(CLOSE_WAIT);
            frame = done.is_some();
        }
        // Nor is waiting for a file another tool is writing.
        if frame && close.finds_emptied(done.as_ref()) {
            close.copy_now(copies_dir().as_deref());
            frame = false;
        }
        if frame {
            close.write(done);
            return;
        }
        // A slow save (a locked folder, a slow disk), or a wait: the last write goes to a
        // thread of its own, which doesn't race a running save with the file and base it
        // began with.
        let mut save = std::mem::take(&mut self.save);
        spawn_close(self.folder.clone(), move || {
            // (Nothing to wait for when no save runs.)
            let done = done.or_else(|| save.wait(CLOSE_WAIT_MORE));
            close.write(done);
        });
    }
}

/// `text` as the body of a new note: itself, or under a heading saying it's a copy.
fn copy_body(text: &str, copy: bool) -> String {
    if copy { format!("# {} (your copy)\n\n{text}", new_title(text)) } else { text.to_string() }
}
