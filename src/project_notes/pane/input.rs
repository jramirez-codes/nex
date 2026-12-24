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
        let started = self.editor.start_reading();
        if started {
            self.editor.close_find();
        }
        started
    }

    /// The reading under way, if any. The note takes no typing meanwhile.
    pub fn reading(&self) -> Option<reading::ReadingState> {
        self.editor.reading()
    }

    /// Whether the note's search field is open, or will be once what waits for the text is in.
    pub fn finding(&self) -> bool {
        self.editor.finding()
            || !self.loaded
                && self.early.iter().fold(false, |open, early| match early {
                    Early::Key(Key::Escape, _) => false,
                    Early::Key(Key::F, m) if Editor::wants(Key::F, *m) => !open,
                    _ => open,
                })
    }

    /// A key for the editor, or for the reading under way; whether it used it. Escape is used
    /// only by a reading or an open search field.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if let Some(used) = self.editor.reading_key(key, modifiers) {
            return used;
        }
        if key == Key::Escape && !self.finding() {
            return false;
        }
        if !self.loaded {
            // Kept for when the text is in, rather than lost to it.
            let wanted = key == Key::Escape || Editor::wants(key, modifiers);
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

    /// The selected text, if any (for a copy, the edit menu's included).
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
