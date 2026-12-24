//! Deleting notes in the background: a note going is left out of the list until the
//! delete is done, and how each one went is told.

use std::io;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::project_notes::Note;
use crate::project_notes::library::Library;
use crate::project_notes::pane::{self, Doomed};
use crate::project_notes::store::{self, Folder, Identity};

/// How long a delete or a move waits for closed panes' last writes into its folder.
pub(super) const CLOSES_WAIT: Duration = Duration::from_secs(60);

/// How often [`finish_deletes`](Library::finish_deletes) looks whether the deletes are done.
const DELETE_POLL: Duration = Duration::from_millis(10);

/// What is kept about a delete under way: the folder, the file asked for, which note, and the
/// copies of unsaved text to remove once it worked.
pub(super) type Deleting = (Folder, String, Identity, Vec<PathBuf>);

/// A note being deleted, left out of every listing until that is done.
pub(super) struct Going {
    pub(super) folder: Folder,
    /// The file name the delete was asked under.
    file: String,
    identity: Identity,
    /// Its row as last listed: shown again if the delete fails.
    pub(super) row: Option<Note>,
}

impl Going {
    /// Whether `note`, listed in its folder, is the one going: by identity, so another note
    /// that takes its name still shows. One nothing recorded is its name and file time.
    pub(super) fn is(&self, note: &Note) -> bool {
        self.identity.is(note) && (self.identity.started_by.is_some() || note.file == self.file)
    }
}

/// How one delete went.
pub struct Deleted {
    pub folder: Folder,
    /// The name the note had when it was deleted (a save it waited for may have renamed it).
    pub file: String,
    /// `NotFound` when it was gone already.
    pub result: io::Result<()>,
    /// The copies of its panes' unsaved text still on disk: none when it was deleted.
    pub copies: Vec<PathBuf>,
}

impl Library {
    /// Delete the note `identity` of `dir`, last seen as `file` (its file and index entry,
    /// [`store::delete`]), in the background, and take it out of the list now, and of every
    /// listing until it's done. Another note that has taken the name is left alone. Closed
    /// panes' writes into `dir` and `saves`, the saves its panes had running, are waited for
    /// first, and the name they left the note under is what is deleted. `copies` of unsaved
    /// text are removed once it's gone. What happens to it is told by
    /// [`poll_deleted`](Self::poll_deleted).
    pub fn delete(&mut self, ctx: &egui::Context, dir: Folder, file: String, identity: Identity, mut saves: Vec<Doomed>, copies: Vec<PathBuf>) {
        self.going.push(Going { folder: dir.clone(), file: file.clone(), identity: identity.clone(), row: None });
        if let Some(listed) = self.notes(&dir).map(<[Note]>::to_vec) {
            self.set(dir.clone(), listed);
        }
        let (folder, mut name, made) = (dir.clone(), file.clone(), copies.clone());
        self.deleting.push("nex-note-delete", ctx.clone(), (dir, file, identity.clone(), copies), move || {
            let result = delete_after(&folder, &mut name, identity, &mut saves);
            if result.is_ok() {
                made.iter().for_each(|path| _ = std::fs::remove_file(path));
            }
            (name, result)
        });
    }

    /// Wait until every delete and move under way has finished, or `limit` has passed: for
    /// the app's quit. How they went is dropped; a failed delete's copies stay, and the next
    /// run says so.
    pub fn finish_deletes(&mut self, limit: Duration) {
        let deadline = Instant::now() + limit;
        loop {
            self.deleting.poll();
            self.moving.poll();
            if (self.deleting.is_empty() && self.moving.is_empty()) || Instant::now() >= deadline {
                return;
            }
            std::thread::sleep(DELETE_POLL);
        }
    }

    /// The deletes that finished (a thread that died is `Other`).
    pub fn poll_deleted(&mut self) -> Vec<Deleted> {
        let done = self.deleting.poll();
        done.into_iter()
            .map(|((folder, asked, identity, mut copies), done)| {
                let (file, result) = done.unwrap_or_else(|| (asked.clone(), Err(io::Error::other("the delete didn't finish"))));
                copies.retain(|path| path.exists());
                self.done_going(&folder, &asked, &identity, &result);
                Deleted { folder, file, result, copies }
            })
            .collect()
    }

    /// Whether `file` of `folder` is a note being deleted: not to be opened. Not once another
    /// note is listed under the name.
    pub fn is_deleting(&self, folder: &Folder, file: &str) -> bool {
        let named = |g: &Going| g.file == file || g.row.as_ref().is_some_and(|n| n.file == file);
        self.going.iter().any(|g| g.folder == *folder && named(g)) && !self.notes(folder).unwrap_or_default().iter().any(|n| n.file == file)
    }

    /// The delete of note `identity` of `dir`, asked as `file`, is done: listings show it
    /// again if it's still there, from now.
    fn done_going(&mut self, dir: &Folder, file: &str, identity: &Identity, result: &io::Result<()>) {
        let Some(at) = self.going.iter().position(|g| g.folder == *dir && g.file == file && g.identity == *identity) else { return };
        let going = self.going.remove(at);
        // A listing begun before now may hold what was deleted.
        self.put_at.insert(dir.clone(), Instant::now());
        let failed = result.as_ref().is_err_and(|e| e.kind() != io::ErrorKind::NotFound);
        let Some(row) = going.row.filter(|_| failed) else { return };
        let mut notes = self.notes(dir).unwrap_or_default().to_vec();
        if !notes.iter().any(|n| n.file == row.file) {
            notes.push(row);
            self.set(dir.clone(), notes);
        }
    }
}

/// Wait for closed panes' writes into `dir` and for `saves`, then delete the note
/// `identity`: at `file` when the note there is that one, else where the listing has it
/// now (`file` becomes that name). A write still running stops the delete; after a failed
/// save, a note that isn't found is that save's error, as it may have renamed it.
fn delete_after(dir: &Folder, file: &mut String, mut identity: Identity, saves: &mut [Doomed]) -> io::Result<()> {
    // A closed pane's last write still running would make the note again.
    if !pane::wait_closes(dir, CLOSES_WAIT) {
        return Err(io::Error::new(io::ErrorKind::TimedOut, "the note is still being saved"));
    }
    let mut failed = None;
    for save in saves {
        match save.settle()? {
            // The name it left the note under; and if it had to make the note again, that
            // one is it now.
            Ok(Some(note)) => {
                identity = Identity::of(&note);
                *file = note.file;
            }
            Ok(None) => {}
            Err(e) => failed = Some(e),
        }
    }
    // Only the note that was asked for, wherever it is: the machine that has it checks and
    // removes it under one lock.
    match store::delete(dir, file, &identity) {
        Ok(name) => {
            *file = name;
            Ok(())
        }
        // After a failed save, a note that isn't found is that save's error: it may have
        // renamed it.
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(failed.unwrap_or(e)),
        Err(e) => Err(e),
    }
}
