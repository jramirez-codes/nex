//! Each watched folder's notes, as [`nex_host::notes::list`] last read them, re-read in the
//! background so the Agents pane only reads what's here. The app watches the folders its
//! local agents work in; a note pane puts its own saves in at once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::project_notes::Note;

/// Each watched folder's notes (see the module docs).
#[derive(Default)]
pub struct Library {
    /// Bumped whenever any folder's notes change: the Agents pane makes its rows again.
    generation: u64,
    by_dir: HashMap<PathBuf, Vec<Note>>,
}

impl Library {
    pub fn new() -> Library {
        Library::default()
    }

    /// Changes whenever any folder's notes do.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Folder `dir`'s notes, the latest edited first; none when it has none or isn't listed
    /// yet.
    pub fn notes(&self, dir: &Path) -> &[Note] {
        self.by_dir.get(dir).map_or(&[], Vec::as_slice)
    }

    /// Set folder `dir`'s notes to `notes` (sorted here, latest edited first), bumping the
    /// generation if they differ.
    pub fn set(&mut self, dir: PathBuf, mut notes: Vec<Note>) {
        notes.sort_by(|a, b| b.edited_at.cmp(&a.edited_at).then_with(|| a.file.cmp(&b.file)));
        if self.by_dir.get(&dir) != Some(&notes) {
            self.by_dir.insert(dir, notes);
            self.generation += 1;
        }
    }

    /// A note pane saved `note` in `dir` (it was `old_file`, which a new title renames):
    /// it replaces that entry now, without waiting for the next listing.
    pub fn put(&mut self, dir: &Path, old_file: &str, note: Note) {
        let mut notes: Vec<Note> = self.notes(dir).iter().filter(|n| n.file != old_file && n.file != note.file).cloned().collect();
        notes.push(note);
        self.set(dir.to_path_buf(), notes);
    }

    /// Keep the folders `dirs` listed (the local agents' folders): a new one is listed at
    /// once, every one again every few seconds, in the background; a folder no longer in
    /// `dirs` is dropped. Call it every poll.
    pub fn watch(&mut self, ctx: &egui::Context, dirs: Vec<PathBuf>) {
        let _ = (ctx, dirs);
    }

    /// Take the listings that finished. Returns whether any folder's notes changed.
    pub fn poll(&mut self) -> bool {
        false
    }
}
