//! Each watched folder's notes, as [`store::list`](crate::project_notes::store::list) last
//! read them, re-read in the background so the Agents pane only reads what's here. Folders
//! are [`Folder`]s: on this machine, or on an ssh host (listed through its nex-host). The app
//! watches the folders its agents work in; a note pane puts its own saves in at once.

use std::collections::HashMap;
use std::io;
use std::time::{Duration, Instant};

use crate::jobs::Job;
use crate::project_notes::Note;
use crate::project_notes::store::{self, Folder};

/// How long after a folder's listing finished it is listed again.
const RELIST_AFTER: Duration = Duration::from_secs(3);

/// What one listing job brings back: each folder it listed and what it found.
type Listing = Vec<(Folder, io::Result<Vec<Note>>)>;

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
    /// The listing under way, one job for every folder it was started for, and when it
    /// started.
    listing: Job<Listing>,
    listing_since: Option<Instant>,
    /// When a note pane last [`put`](Library::put) a save into each folder: a listing that
    /// started before it may not have seen that save, and is dropped for that folder.
    put_at: HashMap<Folder, Instant>,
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
        match self.by_dir.get(folder) {
            Some(notes) => Some(notes.as_slice()),
            None if folder.is_local() => Some(&[]),
            None => None,
        }
    }

    /// Set folder `dir`'s notes to `notes` (sorted here, latest edited first), bumping the
    /// generation if they differ.
    pub fn set(&mut self, dir: Folder, mut notes: Vec<Note>) {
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

    /// Keep the folders `dirs` listed (the agents' folders): a new one is listed at once,
    /// every one again every few seconds, in the background; a folder no longer in `dirs` is
    /// dropped. Call it every poll.
    pub fn watch(&mut self, ctx: &egui::Context, dirs: Vec<Folder>) {
        self.watched.retain(|d, _| dirs.contains(d));
        self.put_at.retain(|d, _| dirs.contains(d));
        let mut dropped_notes = false;
        self.by_dir.retain(|d, notes| {
            let keep = dirs.contains(d);
            dropped_notes |= !keep && !notes.is_empty();
            keep
        });
        if dropped_notes {
            self.generation += 1;
        }
        self.requested.clone_from(&dirs);
        if self.listing.running() {
            return;
        }
        let now = Instant::now();
        let mut due = Vec::new();
        for dir in dirs {
            let fresh = self.watched.get(&dir).is_some_and(|at| now.duration_since(*at) < RELIST_AFTER);
            if !fresh && !due.contains(&dir) {
                due.push(dir);
            }
        }
        if due.is_empty() {
            return;
        }
        let started = self.listing.start("nex-notes-list", ctx.clone(), move || {
            due.into_iter()
                .map(|dir| {
                    let notes = store::list(&dir);
                    (dir, notes)
                })
                .collect()
        });
        if started {
            self.listing_since = Some(now);
        } else {
            // Try again in a few seconds rather than every poll.
            self.watched.values_mut().for_each(|at| *at = now);
        }
    }

    /// Take the listings that finished. Returns whether any folder's notes changed.
    pub fn poll(&mut self) -> bool {
        let Some(listed) = self.listing.poll() else { return false };
        let before = self.generation;
        let now = Instant::now();
        for (dir, notes) in listed {
            // A folder dropped while its listing ran stays dropped.
            if !self.watching(&dir) {
                continue;
            }
            // A save put in after the listing began: the listing may predate it (a renamed
            // note's old name). Listed again on the next watch.
            if self.listing_since.zip(self.put_at.get(&dir)).is_some_and(|(since, put)| *put >= since) {
                continue;
            }
            self.watched.insert(dir.clone(), now);
            if let Ok(notes) = notes {
                self.set(dir, notes);
            }
        }
        self.generation != before
    }

    /// Whether `dir` is among the folders kept listed: it was asked for and not dropped since.
    fn watching(&self, dir: &Folder) -> bool {
        self.requested.iter().any(|d| d == dir)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn note(file: &str, edited_at: u64) -> Note {
        Note { file: file.into(), title: file.into(), started_by: None, started_at: 0, edited_by: None, edited_at, checked: 0, boxes: 0 }
    }

    #[test]
    fn an_unknown_folder_has_no_notes() {
        let library = Library::new();
        assert!(library.notes(&Folder::local(PathBuf::from("/tmp/nowhere"))).is_some_and(<[Note]>::is_empty));
        assert_eq!(library.generation(), 0);
    }

    #[test]
    fn set_sorts_the_latest_first_and_bumps_the_generation_on_change() {
        let mut library = Library::new();
        let dir = Folder::local(PathBuf::from("/tmp/demo"));
        library.set(dir.clone(), vec![note("a.md", 1), note("b.md", 5), note("c.md", 3)]);
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["b.md", "c.md", "a.md"]);
        assert_eq!(library.generation(), 1);
        // The same notes again change nothing.
        library.set(dir.clone(), vec![note("c.md", 3), note("a.md", 1), note("b.md", 5)]);
        assert_eq!(library.generation(), 1);
    }

    #[test]
    fn put_replaces_a_renamed_note() {
        let mut library = Library::new();
        let dir = Folder::local(PathBuf::from("/tmp/demo"));
        library.set(dir.clone(), vec![note("untitled.md", 1), note("other.md", 2)]);
        library.put(&dir, "untitled.md", note("plan.md", 9));
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["plan.md", "other.md"]);
        assert_eq!(library.generation(), 2);
    }

    #[test]
    fn a_dropped_folder_loses_its_notes() {
        let mut library = Library::new();
        let (keep, drop) = (Folder::local(PathBuf::from("/tmp/keep")), Folder::local(PathBuf::from("/tmp/drop")));
        library.set(keep.clone(), vec![note("a.md", 1)]);
        library.set(drop.clone(), vec![note("b.md", 1)]);
        let before = library.generation();
        library.watch(&egui::Context::default(), vec![keep.clone()]);
        assert!(library.notes(&drop).unwrap_or_default().is_empty());
        assert_eq!(library.notes(&keep).unwrap_or_default().len(), 1);
        assert_eq!(library.generation(), before + 1);
    }

    #[test]
    fn watching_lists_a_folder_in_the_background() {
        let ctx = egui::Context::default();
        let path = std::env::temp_dir().join(format!("nex-library-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a temp folder");
        let dir = Folder::local(path.clone());
        let mut library = Library::new();
        library.watch(&ctx, vec![dir.clone()]);
        assert!(library.listing.running());
        for _ in 0..500 {
            library.poll();
            if !library.listing.running() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!library.listing.running());
        assert!(library.watched.contains_key(&dir));
        // Just listed: another watch starts nothing.
        library.watch(&ctx, vec![dir.clone()]);
        assert!(!library.listing.running());
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn a_listing_that_began_before_a_put_doesnt_undo_it() {
        let path = std::env::temp_dir().join(format!("nex-library-put-{}", std::process::id()));
        let notes_dir = nex_host::notes::notes_dir(&path);
        let dir = Folder::local(path.clone());
        std::fs::create_dir_all(&notes_dir).unwrap();
        std::fs::write(notes_dir.join("untitled.md"), "# Untitled\n").unwrap();
        let ctx = egui::Context::default();
        let mut library = Library::new();
        library.watch(&ctx, vec![dir.clone()]);
        // A save renames the note while that listing (of the old name) runs.
        library.put(&dir, "untitled.md", note("plan.md", 9));
        for _ in 0..200 {
            if library.listing.thread_ended() && !library.listing.running() {
                break;
            }
            library.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        library.poll();
        let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
        assert_eq!(files, ["plan.md"]);
        let _ = std::fs::remove_dir_all(&path);
    }
}
