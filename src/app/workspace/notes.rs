//! Project notes in the window: opening a note pane from the Agents pane (focusing the one
//! already showing that note), making a new note, which note the tab on screen shows, and
//! keeping the local agents' folders' notes listed (`App::project_notes`). (Being built.)

use std::path::PathBuf;

use crate::app::App;
use crate::pane::PaneId;

impl App {
    /// Open note `file` of folder `dir` in a pane beside `from` (the Agents pane that asked),
    /// or focus the pane already showing it.
    pub(in crate::app) fn open_note(&mut self, ctx: &egui::Context, from: PaneId, dir: PathBuf, file: String) {
        let _ = (ctx, from, dir, file);
    }

    /// Make a note `Untitled` in folder `dir`, then open it as [`open_note`](Self::open_note)
    /// does, with the caret in its title.
    pub(in crate::app) fn new_note(&mut self, ctx: &egui::Context, from: PaneId, dir: PathBuf) {
        let _ = (ctx, from, dir);
    }

    /// The note (folder, file) a note pane of the tab on screen shows, the focused pane's
    /// first: the Agents pane highlights its row.
    pub(in crate::app) fn shown_note(&self) -> Option<(PathBuf, String)> {
        None
    }
}
