//! The live-preview markdown editor, in the style of Obsidian: one centred column where
//! markdown renders as you type, and only the block holding the caret shows its raw syntax.
//! (Being built: this is its interface, with a placeholder body.)

use egui::{Id, Key, Modifiers, Painter, Rect, Ui};

use crate::ui::theme::Theme;

/// What [`Editor::show`] needs besides where.
pub struct EditorArgs<'a> {
    /// The editor's own id, for its widgets and what egui keeps for it.
    pub id: Id,
    pub theme: &'a Theme,
    /// Its pane has the keyboard: the caret is drawn (and blinks).
    pub focused: bool,
    /// Animations are on.
    pub animate: bool,
}

/// What a frame of the editor did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorOutput {
    /// The text changed this frame (a click ticked a checkbox).
    pub changed: bool,
    /// It shows a blinking caret: the app keeps repainting for it.
    pub blinks: bool,
}

/// A live-preview editor over one markdown text (see the module docs).
pub struct Editor {
    text: String,
    changed: bool,
}

impl Editor {
    pub fn new(text: &str) -> Editor {
        Editor { text: text.to_string(), changed: false }
    }

    /// The whole text, lines joined with `\n` (ending in one when the text it was given did).
    pub fn text(&self) -> String {
        self.text.clone()
    }

    /// Replace the text (it changed on disk): the caret stays on its line and column, as far
    /// as the new text has them. Doesn't count as a change ([`take_changed`](Self::take_changed)).
    pub fn set_text(&mut self, text: &str) {
        self.text = text.to_string();
    }

    /// Put the caret at the end of the first line (a new note's title) and select that
    /// line's text after its `# `, so typing replaces `Untitled`.
    pub fn caret_to_title(&mut self) {}

    /// Whether the text changed (typing, a key, a paste, a ticked checkbox) since the last
    /// call; clears it.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// A key for the editor (arrows, Home/End, Enter, Backspace, Delete, Tab, Ctrl+A, …).
    /// Returns whether it used it.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let _ = (key, modifiers);
        false
    }

    /// Typed text, at the caret (over the selection).
    pub fn insert_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.changed = true;
    }

    /// Pasted text, at the caret (over the selection); newlines make lines.
    pub fn paste(&mut self, text: &str) {
        self.insert_text(text);
    }

    /// The selected text, if anything is selected.
    pub fn copy(&self) -> Option<String> {
        None
    }

    /// The selected text, taken out.
    pub fn cut(&mut self) -> Option<String> {
        None
    }

    /// Draw the editor into `rect` (scrolling inside it) and handle the mouse there: clicks
    /// place the caret, a click on a checkbox ticks it.
    pub fn show(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: EditorArgs) -> EditorOutput {
        let _ = (ui, painter, rect, args);
        EditorOutput::default()
    }
}
