//! Moving between folders: opening one, Up, Back and Forward with their history, and putting
//! the cursor on a given item.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::file_explorer::{After, FileExplorer};

/// How many folders Back remembers.
const HISTORY: usize = 100;

impl FileExplorer {
    /// Open `dir`, remembering this folder for Back.
    pub fn navigate(&mut self, dir: PathBuf) {
        if dir != self.dir {
            self.back.push(self.dir.clone());
            if self.back.len() > HISTORY {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.go_to(dir);
    }

    /// Show `dir` without touching the history.
    fn go_to(&mut self, dir: PathBuf) {
        let from = std::mem::replace(&mut self.dir, dir);
        self.entries.clear();
        self.marked.clear();
        self.selecting = false;
        self.selected = 0;
        self.scroll.set(0.0);
        self.location = None;
        self.rename = None;
        self.find = None;
        // The folder left's error isn't this one's (it would show while a big folder loads).
        self.error = None;
        self.awaiting = Some(Instant::now());
        // Whatever the folder left is still being read is no longer wanted.
        self.listing.cancel();
        // Applied when the listing lands, within the wait or later.
        self.after_listing(After::Towards(from));
        self.refresh();
        self.reveal = true;
    }

    /// When `from` is inside the folder now shown, select the item that leads back to it
    /// (going up from `a/b/c` to `a` selects `b`).
    pub(in crate::file_explorer) fn select_towards(&mut self, from: &Path) {
        let Some(name) = from.strip_prefix(&self.dir).ok().and_then(|rest| rest.components().next()) else { return };
        let name = name.as_os_str().to_string_lossy();
        if let Some(i) = self.entries.iter().position(|e| e.name == name) {
            self.selected = i;
        }
    }

    /// Put the cursor on `item` (an entry of this folder) and scroll it into view, showing
    /// hidden files first if it is one.
    pub fn reveal_item(&mut self, item: &Path) {
        if item.parent() != Some(self.dir.as_path()) {
            return;
        }
        if !self.show_hidden && item.file_name().is_some_and(|n| n.as_encoded_bytes().starts_with(b".")) {
            self.show_hidden = true;
            self.refresh();
        }
        if self.listing.running() {
            self.after_listing(After::Select(item.to_path_buf()));
        } else {
            self.select_path(item);
        }
    }

    /// Go to the parent folder, selecting the folder we came from.
    pub fn up(&mut self) {
        if let Some(parent) = self.dir.parent().map(Path::to_path_buf) {
            self.navigate(parent);
        }
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    /// The folder before this one.
    pub fn go_back(&mut self) {
        if let Some(dir) = self.back.pop() {
            self.forward.push(self.dir.clone());
            self.go_to(dir);
        }
    }

    /// The folder Back left.
    pub fn go_forward(&mut self) {
        if let Some(dir) = self.forward.pop() {
            self.back.push(self.dir.clone());
            self.go_to(dir);
        }
    }
}
