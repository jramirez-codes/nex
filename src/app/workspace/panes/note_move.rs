//! Moving a note into a folder: the dialog that asks which, and the move.

use crate::app::App;
use crate::project_notes::Folder;
use crate::project_notes::store::Identity;

impl App {
    /// Ask which folder to move note `file` of `folder` into, which the Agents pane's row calls
    /// `title`.
    pub(in crate::app) fn ask_move_note(&mut self, _folder: Folder, _file: String, _title: String, _identity: Identity) {}
}
