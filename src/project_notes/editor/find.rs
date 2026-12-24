//! Find in the note.

use egui::{Key, Modifiers};

use crate::project_notes::editor::Editor;

/// The search of a note, while its field is open.
pub struct Find {}

impl Editor {
    /// Open the search field.
    pub(super) fn open_find(&mut self) {}

    /// A key while the search field is open: `Some` is whether it used it. `None` while closed.
    pub(super) fn find_key(&mut self, _key: Key, _modifiers: Modifiers) -> Option<bool> {
        None
    }

    /// Text typed or pasted while the search field is open goes into it; whether it did.
    pub(super) fn find_type(&mut self, _text: &str) -> bool {
        false
    }
}
