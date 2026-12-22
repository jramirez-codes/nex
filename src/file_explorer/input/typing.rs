//! Where the keyboard goes: whether a text field or dialog has it, what Escape would close,
//! typed text, and copy / cut from a text field.

use crate::file_explorer::FileExplorer;

impl FileExplorer {
    /// A text field (location bar or rename) has the keyboard: keys and typed text go there
    /// before any shortcut.
    pub fn editing(&self) -> bool {
        self.location.is_some() || self.rename.is_some()
    }

    /// A dialog (delete confirmation, Properties) is open and reads the keyboard itself.
    pub fn modal_open(&self) -> bool {
        self.confirm_delete.is_some() || self.properties.is_some() || self.pending_properties.is_some()
    }

    /// Whether Escape would close something here rather than reach the listing's own keys:
    /// the location bar or a rename being edited, type-to-find, or a selection of marked
    /// items. The phone's Back closes these first, as Escape does.
    pub fn escape_closes(&self) -> bool {
        self.location.is_some() || self.rename.is_some() || self.find.is_some() || !self.marked.is_empty() || self.selecting
    }

    /// Typed text: into the location bar or rename field, else type-to-find. Returns whether
    /// it was used.
    pub fn text(&mut self, text: &str) -> bool {
        if let Some(field) = self.location.as_mut() {
            field.insert(text);
        } else if let Some(r) = self.rename.as_mut() {
            r.field.insert(text);
        } else {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            // Space marks items, unless it's part of a name being typed.
            if text.is_empty() || (text.trim().is_empty() && self.find.is_none()) {
                return false;
            }
            self.find_type(&text);
        }
        true
    }

    /// Ctrl+C / Ctrl+X while a text field has the keyboard: its selected text.
    pub fn edit_clipboard(&mut self, cut: bool) -> Option<String> {
        let field = match (self.location.as_mut(), self.rename.as_mut()) {
            (Some(f), _) => f,
            (None, Some(r)) => &mut r.field,
            (None, None) => return None,
        };
        let s = if cut { field.cut() } else { field.selected_text() };
        (!s.is_empty()).then_some(s)
    }
}
