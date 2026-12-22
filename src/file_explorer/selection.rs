//! The cursor and the marked items: opening the one under the cursor, moving it, marking and
//! what an operation applies to; also the view toggles (hidden files, list or grid).

use std::path::PathBuf;

use crate::config::View;
use crate::file_explorer::FileExplorer;

impl FileExplorer {
    /// Open a folder in place, or a file with the desktop's default app.
    pub fn activate(&mut self, index: usize) {
        let Some(entry) = self.entries.get(index) else { return };
        if entry.is_dir {
            let path = entry.path.clone();
            self.navigate(path);
        } else if let Some(t) = self.transport() {
            let msg = format!("Files on {} can't be opened here: open a terminal in this folder instead", t.label());
            self.set_status(msg, true);
        } else {
            crate::platform::open_uri(entry.path.as_os_str());
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.entries.is_empty() {
            return;
        }
        let last = self.entries.len() as isize - 1;
        self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
        self.reveal = true;
    }

    pub fn toggle_hidden(&mut self) {
        self.show_hidden = !self.show_hidden;
        self.refresh();
        self.reveal = true;
    }

    pub fn toggle_view(&mut self) {
        self.view = match self.view {
            View::List => View::Grid,
            View::Grid => View::List,
        };
        self.reveal = true;
    }

    pub fn select_all(&mut self) {
        self.marked = self.entries.iter().map(|e| e.path.clone()).collect();
    }

    pub fn clear_selection(&mut self) {
        self.marked.clear();
        self.selecting = false;
    }

    pub(in crate::file_explorer) fn toggle_mark(&mut self, i: usize) {
        let Some(path) = self.entries.get(i).map(|e| e.path.clone()) else { return };
        if !self.marked.remove(&path) {
            self.marked.insert(path);
        }
        self.selected = i;
    }

    pub(in crate::file_explorer) fn is_marked(&self, i: usize) -> bool {
        self.entries.get(i).is_some_and(|e| self.marked.contains(&e.path))
    }

    /// What an operation applies to: the marked items (in listing order), or the cursor's.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            self.entries.get(self.selected).map(|e| vec![e.path.clone()]).unwrap_or_default()
        } else {
            self.entries.iter().filter(|e| self.marked.contains(&e.path)).map(|e| e.path.clone()).collect()
        }
    }
}
