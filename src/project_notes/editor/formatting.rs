//! Formatting from the keyboard.

use crate::project_notes::editor::Editor;

/// What [`Editor::toggle_mark`] puts around text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Bold,
    Italic,
}

impl Editor {
    /// Put `mark` around the selection or the caret's word, or take it off.
    pub(super) fn toggle_mark(&mut self, _mark: Mark) {}

    /// Make the selection or the caret's word a link.
    pub(super) fn make_link(&mut self) {}

    /// Tick or untick the tasks on the selected lines.
    pub(super) fn toggle_tasks(&mut self) {}

    /// A URL pasted over selected text makes that text a link; whether it did.
    pub(super) fn paste_link(&mut self, _text: &str) -> bool {
        false
    }
}
