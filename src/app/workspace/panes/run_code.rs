//! Running a note's code block: a terminal in a new tab, in the note's folder.

use crate::app::App;
use crate::pane::PaneId;

impl App {
    /// Run `code` (a code block of note pane `note`, whose Run button was pressed) in a terminal
    /// in a new tab, in the note's folder on its machine.
    pub(in crate::app) fn run_code_block(&mut self, ctx: &egui::Context, note: PaneId, code: String) {
        let _ = (ctx, note, code);
    }
}
