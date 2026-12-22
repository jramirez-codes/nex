//! What the user does to a note's text: keys, typing, the clipboard, the selection and the
//! Reading aid.

use crate::project_notes::editor::Editor;
use crate::project_notes::pane::load::Early;
use egui::{Key, Modifiers, Rect};

use crate::project_notes::editor::reading;
use crate::project_notes::pane::NotePane;

impl NotePane {
    /// Start the Reading aid on the selection; false when it has nothing to read.
    pub fn start_reading(&mut self) -> bool {
        self.editor.start_reading()
    }

    /// The reading under way, if any. The note takes no typing meanwhile.
    pub fn reading(&self) -> Option<reading::ReadingState> {
        self.editor.reading()
    }

    /// A key for the editor, or for the reading under way; whether it used it. Escape is used
    /// only by a reading.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if let Some(used) = self.editor.reading_key(key, modifiers) {
            return used;
        }
        if key == Key::Escape {
            return false;
        }
        if !self.loaded {
            // Kept for when the text is in, rather than lost to it.
            let wanted = Editor::wants(key, modifiers);
            if wanted {
                self.early.push(Early::Key(key, modifiers));
            }
            return wanted;
        }
        let used = self.editor.key(key, modifiers);
        self.note_changes();
        used
    }

    /// Typed text, at the caret.
    pub fn insert_text(&mut self, text: &str) {
        if !self.loaded {
            self.early.push(Early::Text(text.to_string()));
            return;
        }
        if self.reading().is_some() {
            return;
        }
        self.editor.insert_text(text);
        self.note_changes();
    }

    /// Pasted text, at the caret.
    pub fn paste(&mut self, text: &str) {
        if !self.loaded {
            self.early.push(Early::Paste(text.to_string()));
            return;
        }
        if self.reading().is_some() {
            return;
        }
        self.editor.paste(text);
        self.note_changes();
    }

    /// The selected text, if any.
    pub fn copy(&self) -> Option<String> {
        self.editor.copy()
    }

    /// The selected text, taken out.
    pub fn cut(&mut self) -> Option<String> {
        if self.reading().is_some() {
            return None;
        }
        let text = self.editor.cut();
        self.note_changes();
        text
    }

    /// The selected text, if any (for the edit menu's Copy).
    pub fn selection_text(&self) -> Option<String> {
        self.editor.copy()
    }

    /// Cut the selection out: the text taken, if anything was selected.
    pub fn cut_selection(&mut self) -> Option<String> {
        self.cut()
    }

    /// Whether something is selected.
    pub fn has_selection(&self) -> bool {
        self.editor.has_selection()
    }

    /// Select the caret's line.
    pub fn select_line(&mut self) {
        self.editor.select_line();
    }

    /// Select the whole note.
    pub fn select_all(&mut self) {
        self.editor.select_all();
    }

    /// Select nothing.
    pub fn clear_selection(&mut self) {
        self.editor.clear_selection();
    }

    /// Where the selection is on screen, as last painted.
    pub fn selection_rect(&self) -> Option<Rect> {
        self.editor.selection_rect()
    }
}
