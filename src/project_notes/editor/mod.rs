//! The live-preview markdown editor, in the style of Obsidian: one centred column where
//! markdown renders as you type, and raw syntax shows only where the caret touches it (a
//! heading's `#` on its line, a list's marker with the caret in it, the `**` of the bold text
//! it is in, a code block's fences), without moving the text of the line. Without the keyboard
//! (the pane isn't focused) everything renders. Headings and list items fold. It paints
//! itself with egui's painter: no `TextEdit`.
//!
//! This file is the [`Editor`] itself: its state, loading and reading back its text, the caret and
//! the selection. Start here, then `frame` ([`Editor::show`], what happens each frame: laying out,
//! the pointer, scrolling, painting, and holding a char in place when the zoom changes). The rest:
//!
//! - `editing` (changing the text at the caret), `formatting` (bold, italic, links and ticking
//!   from the keyboard), `moving` (lines moved up and down), `undo` (its steps) and `folding`
//!   (folds and the caret);
//! - `find`: searching the note;
//! - `outside`: a change of the note by someone else, put into the open text and its undo steps,
//!   and `copies`: which words of mine a step would lose by it;
//! - `input/`: the keys, the mouse and the finger, and opening links;
//! - `model/`: the document as lines, what kind each is, what folds and what raw syntax shows.
//!   Nothing there draws;
//! - `view/`: laying lines out as galleys, painting them, and where a char is;
//! - `reading/`: the Reading aid;
//! - `fresh`: the lines an agent changed, highlighted until they're read;
//! - `tests/`: the whole editor, through a real egui context.
//!
//! The pane around it (saving, which keys reach it) is `project_notes::pane`.
//!
//! The zoom comes in with each frame ([`EditorArgs::zoom`]); when it changes, the editor
//! keeps one char where it was on screen (under a pinch, else the caret, else the top of the
//! view) by scrolling after the new layout, and while two fingers are down the mouse and
//! the finger scroll do nothing.

mod copies;
mod editing;
mod find;
mod folding;
mod formatting;
mod frame;
mod fresh;
mod input;
mod model;
mod moving;
mod outside;
pub mod reading;
#[cfg(test)]
mod tests;
mod undo;
mod view;

pub use input::touch::take_gesture_claim;

use egui::Id;

use crate::project_notes::editor::find::Find;
use crate::project_notes::editor::fresh::Fresh;
use crate::project_notes::editor::input::links::Links;
use crate::project_notes::editor::input::mouse::{Drag, FoldClick};
use crate::project_notes::editor::input::touch::Touch;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::model::fold::{self, Folds};
use crate::project_notes::editor::outside::Outsides;
use crate::project_notes::editor::reading::Reading;
use crate::project_notes::editor::undo::Snap;
use crate::project_notes::editor::view::buttons::ButtonState;
use crate::project_notes::editor::view::highlight::Highlights;
use crate::project_notes::editor::view::{Hit, Layout, LayoutKey};
use crate::ui::motion::scroll::ScrollView;
use crate::ui::overlays::edit_menu::MenuStyle;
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
    /// How big the text is drawn: 1.0 is the normal size (its pane's zoom).
    pub zoom: f32,
    /// A finger is how this pane is used: the code blocks' buttons are easier to hit.
    pub touch: bool,
    /// Ctrl is armed on the phone's keyboard button: a finger's tap on a link opens it, as
    /// Ctrl+click does with a mouse. Without it a tap only places the caret.
    pub ctrl: bool,
}

/// What a frame of the editor did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorOutput {
    /// The text changed this frame (a click ticked a checkbox).
    pub changed: bool,
    /// It shows a blinking caret: the app keeps repainting for it.
    pub blinks: bool,
    /// Selecting ended: ask for the edit menu over the selection, in this style.
    pub menu: Option<MenuStyle>,
    /// A code block's Run button was pressed: the commands to run.
    pub run: Option<String>,
    /// A link was clicked or tapped: the address to open.
    pub open: Option<String>,
}

/// A live-preview editor over one markdown text (see the module docs).
pub struct Editor {
    lines: Vec<String>,
    /// Each line's own number, which it keeps through edits (its folds go by it), and the last
    /// one given.
    ids: Vec<u64>,
    last_id: u64,
    caret: Pos,
    /// The other end of the selection, when something is selected.
    anchor: Option<Pos>,
    /// The x the caret keeps going up and down.
    pref_x: Option<f32>,
    changed: bool,
    scroll: ScrollView,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    /// The changes by others that some undo step still lacks (see `outside`).
    outsides: Outsides,
    /// The last thing was typing a word: more of it joins the same undo step.
    typing: bool,
    /// Scroll the caret into view on the next frame.
    reveal_caret: bool,
    /// Counts the edits, so a layout knows if it still fits the text.
    edits: u64,
    /// The last frame's layout (also what Up and Down move through).
    view: Option<(LayoutKey, Layout)>,
    /// The `ids` of the lines in `view`.
    view_ids: Vec<u64>,
    view_h: f32,
    /// The pane had the keyboard in the last frame.
    focused: bool,
    /// The char a merged change leaves where it is on screen: its line's id, its column, and
    /// how far below the top of the view (see `hold_view`).
    held: Option<(u64, usize, f32)>,
    /// The line Enter made right under a table: while the caret is on it the table stays open, for
    /// another row.
    under_table: Option<u64>,
    /// The closing fence last put in for a typed opening one: Backspace on that takes both.
    added_fence: Option<u64>,
    drag: Drag,
    /// The code blocks' syntax colours, kept per block.
    highlights: Highlights,
    /// The code blocks' Run and Copy buttons.
    buttons: ButtonState,
    /// Selecting by touch or mouse (see `input::touch`).
    touch: Touch,
    /// The folded headings and list items.
    folds: Folds,
    /// The line under the pointer: its fold arrow shows.
    hover_line: Option<usize>,
    /// What the held button or finger pressed, and the edit count then: a click acts on that,
    /// wherever it is by the release (the press can focus the pane, which shows the caret's syntax
    /// and moves things), unless the text changed since.
    pressed: Option<(Hit, u64)>,
    /// The last click that folded or unfolded.
    fold_click: Option<FoldClick>,
    /// The Reading aid, while it runs (see `reading`).
    reading: Option<Reading>,
    /// The lines an agent changed that haven't been read yet (see `fresh`).
    fresh: Fresh,
    /// The search of the note, while its field is open (see `find`).
    find: Option<Find>,
    /// The empty pair of markers just put in: the edit count and caret then, and the mark (see
    /// `formatting`).
    pair: Option<(u64, Pos, formatting::Mark)>,
    /// The link pressed, and the one to open (see `input::links`).
    links: Links,
}

impl Editor {
    pub fn new(text: &str) -> Editor {
        let lines = model::lines_of(text);
        let last_id = lines.len() as u64;
        Editor {
            lines,
            ids: (1..=last_id).collect(),
            last_id,
            caret: Pos::default(),
            anchor: None,
            pref_x: None,
            changed: false,
            scroll: ScrollView::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            outsides: Outsides::default(),
            typing: false,
            reveal_caret: false,
            edits: 0,
            view: None,
            view_ids: Vec::new(),
            view_h: 600.0,
            focused: false,
            held: None,
            under_table: None,
            added_fence: None,
            drag: Drag::None,
            highlights: Highlights::default(),
            buttons: ButtonState::default(),
            touch: Touch::default(),
            folds: Folds::default(),
            hover_line: None,
            pressed: None,
            fold_click: None,
            reading: None,
            fresh: Fresh::default(),
            find: None,
            pair: None,
            links: Links::default(),
        }
    }

    /// `text` as [`text`](Self::text) would give it back once loaded with
    /// [`new`](Self::new) or [`set_text`](Self::set_text) (`\r\n` made `\n`).
    pub fn as_loaded(text: &str) -> String {
        model::join(&model::lines_of(text))
    }

    /// The whole text, lines joined with `\n` (ending in one when the text it was given did).
    pub fn text(&self) -> String {
        model::join(&self.lines)
    }

    /// Replace the text with one loaded anew, with no undo history (a change of the open note
    /// by someone else goes through [`take_outside`](Self::take_outside)): the caret stays on its
    /// line and column, as far as the new text has them. Doesn't count as a change
    /// ([`take_changed`](Self::take_changed)).
    pub fn set_text(&mut self, text: &str) {
        let found = self.before_reload();
        let lines = model::lines_of(text);
        self.ids = fold::carry_ids(&self.lines, &self.ids, &lines, &mut self.last_id);
        self.lines = lines;
        self.caret = model::clamp(&self.lines, self.caret);
        self.anchor = self.anchor.map(|a| model::clamp(&self.lines, a)).filter(|a| *a != self.caret);
        self.undo.clear();
        self.redo.clear();
        self.outsides.clear();
        self.held = None;
        self.typing = false;
        self.edits += 1;
        self.forget_woven();
        self.fresh_reloaded();
        self.after_reload(found);
    }

    /// Put the caret at the end of the first line (a new note's title) and select that
    /// line's text after its `# `, so typing replaces `Untitled`.
    pub fn caret_to_title(&mut self) {
        let end = model::line_len(&self.lines, 0);
        let from = if self.lines[0].starts_with("# ") { 2 } else { 0 };
        self.caret = Pos::new(0, end);
        self.anchor = (from < end).then_some(Pos::new(0, from));
        self.typing = false;
        self.reveal_caret = true;
    }

    /// Whether the text changed (typing, a key, a paste, a ticked checkbox) since the last
    /// call; clears it.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// The caret's line and column (in chars).
    #[cfg(test)]
    pub fn caret(&self) -> (usize, usize) {
        (self.caret.line, self.caret.col)
    }

    /// Put the caret at a line and column, with nothing selected.
    #[cfg(test)]
    pub fn set_caret(&mut self, line: usize, col: usize) {
        self.move_to(model::clamp(&self.lines, Pos::new(line, col)), false);
    }

    // ---- the selection and the caret

    /// The selection's ends, first first.
    fn selection(&self) -> Option<(Pos, Pos)> {
        let a = self.anchor.filter(|a| *a != self.caret)?;
        Some((a.min(self.caret), a.max(self.caret)))
    }

    fn move_to(&mut self, to: Pos, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = to;
        if self.anchor == Some(to) {
            self.anchor = None;
        }
        self.typing = false;
        self.reveal_caret = true;
        self.pref_x = None;
        self.fresh.acted = true;
    }

    fn end(&self) -> Pos {
        let last = self.lines.len() - 1;
        Pos::new(last, model::line_len(&self.lines, last))
    }

    /// The layout of the last frame, if it still fits the text.
    fn fresh(&self) -> Option<&Layout> {
        self.view.as_ref().filter(|(k, l)| k.edits == self.edits && self.caret.line < l.lines.len()).map(|(_, l)| l)
    }
}
