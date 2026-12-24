//! Each watched folder's notes, as [`store::list`](crate::project_notes::store::list) last
//! read them, re-read in the background so the Agents pane only reads what's here. Folders
//! are [`Folder`]s: on this machine, or on an ssh host (listed through its nex-host). The app
//! watches the folders its agents work in; a note pane puts its own saves in at once.
//!
//! Listing jobs run at once: one lists the local folders one by one, and each host has one of
//! its own that lists its folders in one request, so a slow host holds up no local folder and
//! no other host. A host's folders are listed less often than local ones (each listing is a
//! round trip). A host whose nex-host is too old for notes has no notes to show, and isn't
//! asked again for a while (the user may update it by hand meanwhile); one that can't be
//! reached keeps the notes shown last.
//!
//! Start at [`Library`], the notes as they are held here.
//!
//! - `listing`: listing the watched folders in the background.
//! - `deleting`: the deletes under way.

mod deleting;
mod listing;
mod moving;

use std::collections::HashMap;
use std::io;
use std::time::Instant;

use crate::jobs::{Job, Jobs};
use crate::project_notes::Note;
use crate::project_notes::library::deleting::{Deleting, Going};
use crate::project_notes::library::listing::Listing;
use crate::project_notes::store::{Folder, Host};

/// Each watched folder's notes (see the module docs).
#[derive(Default)]
pub struct Library {
    /// Bumped whenever any folder's notes change: the Agents pane makes its rows again.
    generation: u64,
    by_dir: HashMap<Folder, Vec<Note>>,
    /// The folders `watch` was last given.
    requested: Vec<Folder>,
    /// The folders listed so far, and when each one's last listing finished.
    watched: HashMap<Folder, Instant>,
    /// The listing of local folders under way, one job for every folder it was started for,
    /// and when it started.
    listing: Job<Listing>,
    listing_since: Option<Instant>,
    /// The same for each host's folders, a job of their own per host and when it started: a
    /// host that is slow to answer holds up no local folder and no other host.
    host_listings: HashMap<Host, (Job<Listing>, Instant)>,
    /// When a note pane last [`put`](Library::put) a save into each folder: a listing that
    /// started before it may not have seen that save, and is dropped for that folder.
    put_at: HashMap<Folder, Instant>,
    /// The hosts whose nex-host is too old for notes, and when that was found out: their
    /// folders have no notes, and aren't listed again until `listing::OLD_HOST_RECHECK` has passed.
    old_hosts: HashMap<Host, Instant>,
    /// The deletes under way, each with the folder and file it deletes.
    deleting: Jobs<(String, io::Result<()>), Deleting>,
    /// The notes those deletes are for.
    going: Vec<Going>,
    /// The moves to another folder under way.
    moving: Jobs<(String, std::io::Result<Note>), moving::Moving>,
}

impl Library {
    pub fn new() -> Library {
        Library::default()
    }

    /// Changes whenever any folder's notes do.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Folder `folder`'s notes, the latest edited first, or `None` when it has no notes for
    /// nex to show: a folder on a host that hasn't been listed yet, or whose nex-host is too
    /// old for notes. A local folder always has some (none before it's listed). The Agents
    /// pane shows a Notes group exactly when this is `Some`.
    pub fn notes(&self, folder: &Folder) -> Option<&[Note]> {
        if folder.host().is_some_and(|h| self.old_hosts.contains_key(h)) {
            return None;
        }
        match self.by_dir.get(folder) {
            Some(notes) => Some(notes.as_slice()),
            None if folder.is_local() => Some(&[]),
            None => None,
        }
    }

    /// Set folder `dir`'s notes to `notes` (sorted here, latest edited first), bumping the
    /// generation if they differ. A note being deleted stays out, whatever lists it.
    pub fn set(&mut self, dir: Folder, mut notes: Vec<Note>) {
        for going in self.going.iter_mut().filter(|g| g.folder == dir) {
            if let Some(at) = notes.iter().position(|n| going.is(n)) {
                going.row = Some(notes.remove(at));
            }
        }
        notes.sort_by(|a, b| b.edited_at.cmp(&a.edited_at).then_with(|| a.file.cmp(&b.file)));
        if self.by_dir.get(&dir) != Some(&notes) {
            self.by_dir.insert(dir, notes);
            self.generation += 1;
        }
    }

    /// A note pane saved `note` in `dir` (it was `old_file`, which a new title renames):
    /// it replaces that entry now, without waiting for the next listing.
    pub fn put(&mut self, dir: &Folder, old_file: &str, note: Note) {
        let mut notes: Vec<Note> =
            self.notes(dir).unwrap_or_default().iter().filter(|n| n.file != old_file && n.file != note.file).cloned().collect();
        notes.push(note);
        self.put_at.insert(dir.clone(), Instant::now());
        self.set(dir.clone(), notes);
    }

    /// Note `file` of `dir` was deleted: its entry goes now, and a listing that began before
    /// this (and still has it) doesn't bring it back; the next listing is the truth.
    pub fn remove(&mut self, dir: &Folder, file: &str) {
        let Some(listed) = self.notes(dir) else { return };
        let notes: Vec<Note> = listed.iter().filter(|n| n.file != file).cloned().collect();
        self.put_at.insert(dir.clone(), Instant::now());
        self.set(dir.clone(), notes);
    }
}

#[cfg(test)]
mod tests;
