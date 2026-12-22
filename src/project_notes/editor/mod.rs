//! The live-preview markdown editor, in the style of Obsidian: one centred column where
//! markdown renders as you type, and raw syntax shows only where the caret touches it (a
//! heading's `#` on its line, a list's marker with the caret in it, the `**` of the bold text
//! it is in, a code block's fences), without moving the text of the line. Without the keyboard
//! (the pane isn't focused) everything renders. Headings and list items fold. It paints itself with egui's painter: no `TextEdit`.
//!
//! `model` (the document as lines, what kind each is, Enter's list continuation, ticking a
//! task, the text edits: nothing here draws), `inline` (`code`, bold, italic and links as
//! styled spans, and the map from shown chars back to source columns), `reveal` (what raw
//! syntax shows), `fold` (what folds, and what is folded), `view` (laying each
//! line out as a galley, painting them, and answering where a char is and what a click
//! hit), `highlight` (a code block's syntax colours, kept per block), `copy_button` (a code block's
//! Copy button: hover, click, the "Copied" moment), `touch` (selecting by finger or mouse, and
//! when the edit menu is asked for), `reading` (the Reading aid), and this file (the
//! [`Editor`]: caret, selection, keys, undo, scrolling, zoom, the mouse). The pane around it
//! (saving, which keys reach it) is `project_notes::pane`.
//!
//! The zoom comes in with each frame ([`EditorArgs::zoom`]); when it changes, the editor
//! keeps one char where it was on screen (under a pinch, else the caret, else the top of the
//! view) by scrolling after the new layout, and while two fingers are down the mouse and
//! the finger scroll do nothing.

mod copy_button;
mod fold;
mod highlight;
mod inline;
mod model;
pub mod reading;
mod reveal;
mod touch;
mod view;

#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod rule_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod zoom_tests;

pub use touch::take_gesture_claim;

use std::ops::Range;

use egui::{CursorIcon, Id, Key, Modifiers, Painter, PointerButton, Rect, Sense, Ui, Vec2};

use crate::project_notes::editor::fold::Folds;
use crate::project_notes::editor::highlight::Highlights;
use crate::project_notes::editor::model::{LineKind, Pos};
use crate::project_notes::editor::reveal::Reveal;
use crate::project_notes::editor::view::{Arrows, Hit, Layout, LayoutKey};
use crate::ui::edit_menu::MenuStyle;
use crate::ui::scroll::ScrollView;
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
    /// A finger is how this pane is used: the copy button always shows, faintly.
    pub touch: bool,
}

/// What a frame of the editor did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EditorOutput {
    /// The text changed this frame (a click ticked a checkbox).
    pub changed: bool,
    /// It shows a blinking caret: the app keeps repainting for it.
    pub blinks: bool,
    /// Selecting ended: ask for the edit menu over the selection, in this style.
    pub menu: Option<MenuStyle>,
}

/// The most undo steps kept.
const UNDO_DEPTH: usize = 200;

/// The document and caret at one moment, for undo.
#[derive(Clone)]
struct Snap {
    lines: Vec<String>,
    ids: Vec<u64>,
    caret: Pos,
    anchor: Option<Pos>,
}

/// What the held mouse button is doing.
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    /// It pressed text: moving selects.
    Text,
    /// It pressed a checkbox or a fold arrow: releasing ticks or folds.
    Box,
    /// A finger is down: a tap places the caret, a long press selects a word, and moving
    /// scrolls (the scroll view's, not ours).
    Finger,
    /// The finger's long press already took the word under it.
    Held,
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
    /// The last thing was typing a word: more of it joins the same undo step.
    typing: bool,
    /// Scroll the caret into view on the next frame.
    reveal_caret: bool,
    /// Counts the edits, so a layout knows if it still fits the text.
    edits: u64,
    /// The last frame's layout (also what Up and Down move through).
    view: Option<(LayoutKey, Layout)>,
    view_h: f32,
    drag: Drag,
    /// The code blocks' syntax colours, kept per block.
    highlights: Highlights,
    /// The code blocks' Copy buttons.
    copy: copy_button::CopyState,
    /// Selecting by touch or mouse (see `touch`).
    touch: touch::Touch,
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
    reading: Option<reading::Reading>,
}

/// A click on a fold arrow. Clicked again in the same place, it is the same arrow's, though a
/// marker that came to show there has moved it.
#[derive(Clone, Copy)]
struct FoldClick {
    at: egui::Pos2,
    line: usize,
    /// Where the line was on screen, the pane, the zoom, and the edit count and [`Folds::rev`]
    /// after it: any change ends it.
    top: f32,
    pane: Rect,
    zoom: f32,
    edits: u64,
    folds: u64,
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
            typing: false,
            reveal_caret: false,
            edits: 0,
            view: None,
            view_h: 600.0,
            drag: Drag::None,
            highlights: Highlights::default(),
            copy: copy_button::CopyState::default(),
            touch: touch::Touch::default(),
            folds: Folds::default(),
            hover_line: None,
            pressed: None,
            fold_click: None,
            reading: None,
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

    /// Replace the text (it changed on disk): the caret stays on its line and column, as far
    /// as the new text has them. Doesn't count as a change ([`take_changed`](Self::take_changed)).
    pub fn set_text(&mut self, text: &str) {
        let lines = model::lines_of(text);
        self.ids = fold::carry_ids(&self.lines, &self.ids, &lines, &mut self.last_id);
        self.lines = lines;
        self.caret = model::clamp(&self.lines, self.caret);
        self.anchor = self.anchor.map(|a| model::clamp(&self.lines, a)).filter(|a| *a != self.caret);
        self.undo.clear();
        self.redo.clear();
        self.typing = false;
        self.edits += 1;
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
    }

    fn end(&self) -> Pos {
        let last = self.lines.len() - 1;
        Pos::new(last, model::line_len(&self.lines, last))
    }

    /// The layout of the last frame, if it still fits the text.
    fn fresh(&self) -> Option<&Layout> {
        self.view.as_ref().filter(|(k, l)| k.edits == self.edits && self.caret.line < l.lines.len()).map(|(_, l)| l)
    }

    // ---- editing

    fn snapshot(&self) -> Snap {
        Snap { lines: self.lines.clone(), ids: self.ids.clone(), caret: self.caret, anchor: self.anchor }
    }

    fn push_undo(&mut self, snap: Snap) {
        self.undo.push(snap);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    fn checkpoint(&mut self) {
        let snap = self.snapshot();
        self.push_undo(snap);
    }

    /// The text changed under a step already recorded.
    fn edited(&mut self) {
        self.changed = true;
        self.edits += 1;
        debug_assert_eq!(self.lines.len(), self.ids.len());
        self.reveal_caret = true;
        self.pref_x = None;
    }

    fn restore(&mut self, s: Snap) {
        self.lines = s.lines;
        self.ids = s.ids;
        self.caret = s.caret;
        self.anchor = s.anchor;
        self.typing = false;
        self.edited();
    }

    fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            let now = self.snapshot();
            self.redo.push(now);
            self.restore(s);
        }
    }

    fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            let now = self.snapshot();
            self.undo.push(now);
            self.restore(s);
        }
    }

    /// Delete what is selected; whether anything was.
    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        self.take_out(a, b);
        self.caret = a;
        self.anchor = None;
        true
    }

    fn kind_of_line(&self, line: usize) -> LineKind {
        model::classify(&self.lines)[line]
    }

    /// Take `a..b` out of the text. What is left of its lines is the first one, or the last when
    /// the first is gone from its start.
    fn take_out(&mut self, a: Pos, b: Pos) {
        let (a, b) = (model::clamp(&self.lines, a.min(b)), model::clamp(&self.lines, a.max(b)));
        self.ids.drain(if a.col == 0 { a.line..b.line } else { a.line + 1..b.line + 1 });
        model::delete(&mut self.lines, a, b);
    }

    /// Put `text` in at the caret, which goes after it.
    fn put_in(&mut self, text: &str) {
        let (at, before) = (self.caret, self.lines.len());
        self.caret = model::insert(&mut self.lines, at, text);
        self.number_new(at.line, before, at.col == 0);
    }

    /// Number the lines put in where `line` was split, when there were `before` lines: after it,
    /// or before it when what it held went to the last of them.
    fn number_new(&mut self, line: usize, before: usize, above: bool) {
        let at = if above { line } else { line + 1 };
        let new = self.last_id + 1..self.last_id + 1 + (self.lines.len() - before) as u64;
        self.last_id = new.end - 1;
        self.ids.splice(at..at, new);
    }

    /// Delete `from..to` as one step, leaving the caret at `from`.
    fn delete_range(&mut self, from: Pos, to: Pos) {
        self.checkpoint();
        self.take_out(from, to);
        self.caret = from;
        self.anchor = None;
        self.typing = false;
        self.edited();
    }

    fn backspace(&mut self, word: bool) {
        if self.selection().is_some() {
            self.checkpoint();
            self.delete_selection();
            self.typing = false;
            return self.edited();
        }
        let Pos { line, col } = self.caret;
        if col == 0 {
            if line > 0 {
                let prev = Pos::new(line - 1, model::line_len(&self.lines, line - 1));
                self.delete_range(prev, self.caret);
            }
            return;
        }
        let kind = self.kind_of_line(line);
        let marker = model::marker_len(&self.lines[line], kind);
        let to = if (kind.is_list() || kind == LineKind::Quote) && col == marker {
            Pos::new(line, 0)
        } else if word {
            Pos::new(line, model::word_left(&self.lines[line], col))
        } else {
            Pos::new(line, col - 1)
        };
        self.delete_range(to, self.caret);
    }

    fn delete_forward(&mut self, word: bool) {
        if self.selection().is_some() {
            self.checkpoint();
            self.delete_selection();
            self.typing = false;
            return self.edited();
        }
        let Pos { line, col } = self.caret;
        let len = model::line_len(&self.lines, line);
        let to = if col < len {
            Pos::new(line, if word { model::word_right(&self.lines[line], col) } else { col + 1 })
        } else if line + 1 < self.lines.len() {
            // It joins the next line, which a fold would hide.
            let kinds = model::classify(&self.lines);
            self.settle_folds(&kinds);
            if self.folds.is_folded(line) {
                self.folds.toggle(&self.lines, &kinds, &self.ids, self.edits, line);
            }
            Pos::new(line + 1, 0)
        } else {
            return;
        };
        self.delete_range(self.caret, to);
    }

    fn enter(&mut self) {
        self.checkpoint();
        self.delete_selection();
        let from = self.caret.line;
        let (before, col) = (self.lines.len(), self.caret.col);
        // Before an item's text, it moves the item down.
        let kind = self.kind_of_line(from);
        let above = col == 0 || kind.is_list() && col <= model::marker_len(&self.lines[from], kind);
        self.caret = model::enter(&mut self.lines, self.caret);
        self.number_new(from, before, above);
        self.typing = false;
        self.edited();
        self.show_lines(from..self.caret.line);
    }

    /// Tab and Shift+Tab: a list item goes one level in (nothing when no item above lets it) or out,
    /// else spaces.
    fn tab(&mut self, outdent: bool) {
        let line = self.caret.line;
        let list = self.kind_of_line(line).is_list();
        let step = if list { 2 } else { 4 };
        if !outdent && !list {
            return self.insert_text(&" ".repeat(4));
        }
        let spaces = self.lines[line].chars().take_while(|c| *c == ' ').count();
        let kinds = model::classify(&self.lines);
        let by = match model::nesting(&self.lines, &kinds, line) {
            // To the next level in or out, however many spaces the items above are nested by.
            Some((indent, above)) => {
                let level = |indent: usize| above.iter().filter(|a| **a < indent).count();
                let now = level(indent);
                if outdent {
                    let out = (step..=spaces).step_by(step).find(|n| level(indent - n) < now);
                    out.unwrap_or(if now > 0 { spaces } else { spaces.min(step) })
                } else if now < above.len() {
                    (step..).step_by(step).find(|n| level(indent + n) > now).unwrap_or(0)
                } else {
                    0
                }
            }
            None => spaces.min(step),
        };
        if by == 0 {
            return;
        }
        // With everything selected, the caret's line can be folded away.
        self.show_lines(line..line + 1);
        self.checkpoint();
        self.typing = false;
        if outdent {
            self.lines[line].drain(..by);
        } else {
            self.lines[line].insert_str(0, &" ".repeat(by));
        }
        let shift = |p: &mut Pos| {
            if p.line == line {
                p.col = if outdent { p.col.saturating_sub(by) } else { p.col + by };
            }
        };
        shift(&mut self.caret);
        if let Some(a) = self.anchor.as_mut() {
            shift(a);
        }
        self.edited();
        // Indented, it can have become part of what is folded above it.
        self.show_lines(line..line + 1);
    }

    /// Bring the folds up to the text as it is now (an edit may have come since the last layout),
    /// and open those that hide the caret, or a whole selection: typing would change text out of
    /// sight. A selection that is partly in sight (everything, say) leaves them.
    fn settle_folds(&mut self, kinds: &[LineKind]) {
        if self.folds.is_empty() {
            return;
        }
        self.folds.sync(&self.lines, kinds, &self.ids, self.edits);
        let Some((a, b)) = self.selection() else { return self.folds.show(&self.lines, kinds, self.caret.line) };
        if self.folds.hidden(&self.lines, kinds)[a.line..=b.line].iter().all(|h| *h) {
            self.folds.show(&self.lines, kinds, a.line);
            self.folds.show(&self.lines, kinds, b.line);
        }
    }

    /// Open what hides any of `lines`: they were just put in, or are about to change.
    fn show_lines(&mut self, lines: Range<usize>) {
        if self.folds.is_empty() {
            return;
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        loop {
            let hidden = self.folds.hidden(&self.lines, &kinds);
            let Some(line) = lines.clone().find(|l| hidden[*l]) else { break };
            self.folds.show(&self.lines, &kinds, line);
        }
    }

    /// Which lines the folds hide now.
    fn hidden_lines(&mut self) -> Vec<bool> {
        if self.folds.is_empty() {
            return vec![false; self.lines.len()];
        }
        let kinds = model::classify(&self.lines);
        self.settle_folds(&kinds);
        self.folds.hidden(&self.lines, &kinds)
    }

    /// `pos`, or, folded away, the end of the line in sight before it.
    fn in_sight(&mut self, pos: Pos) -> Pos {
        if self.folds.is_empty() {
            return pos;
        }
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        let hidden = self.folds.hidden(&self.lines, &kinds);
        if !hidden[pos.line] {
            return pos;
        }
        let line = hidden[..pos.line].iter().rposition(|h| !h).unwrap_or(0);
        Pos::new(line, model::line_len(&self.lines, line))
    }

    /// The line after `line` (or before it), past what is folded.
    fn line_beside(&mut self, line: usize, after: bool) -> Option<usize> {
        let hidden = self.hidden_lines();
        let shown = |l: &usize| !hidden[*l];
        if after { (line + 1..self.lines.len()).find(shown) } else { (0..line).rev().find(shown) }
    }

    /// Fold or unfold `line`. A caret in what folds goes to the end of `line`.
    fn toggle_fold(&mut self, line: usize) {
        let kinds = model::classify(&self.lines);
        self.folds.sync(&self.lines, &kinds, &self.ids, self.edits);
        self.folds.toggle(&self.lines, &kinds, &self.ids, self.edits, line);
        let inside = |p: Pos| fold::fold_range(&self.lines, &kinds, line).is_some_and(|r| r.contains(&p.line));
        if self.folds.is_folded(line) && (inside(self.caret) || self.anchor.is_some_and(inside)) {
            self.move_to(Pos::new(line, model::line_len(&self.lines, line)), false);
        }
    }

    fn horizontal(&mut self, right: bool, extend: bool, word: bool) {
        if !extend && let Some((a, b)) = self.selection() {
            let to = self.in_sight(if right { b } else { a });
            return self.move_to(to, false);
        }
        let Pos { line, col } = self.caret;
        let len = model::line_len(&self.lines, line);
        let to = match (right, col, len) {
            (false, 0, _) => self.line_beside(line, false).map_or(self.caret, |l| Pos::new(l, model::line_len(&self.lines, l))),
            (false, _, _) => Pos::new(line, if word { model::word_left(&self.lines[line], col) } else { col - 1 }),
            (true, c, l) if c >= l => self.line_beside(line, true).map_or(self.caret, |l| Pos::new(l, 0)),
            (true, _, _) => Pos::new(line, if word { model::word_right(&self.lines[line], col) } else { col + 1 }),
        };
        self.move_to(to, extend);
    }

    /// Up or Down by a visual row (`rows` of them), or a page.
    fn vertical(&mut self, dir: i32, extend: bool, page: bool) {
        // (With everything selected, the caret can be folded away.)
        let caret = if extend { self.caret } else { self.in_sight(self.caret) };
        let mut x = self.pref_x;
        let hidden = self.hidden_lines();
        let last = hidden.iter().rposition(|h| !h).unwrap_or(0);
        // Whether it goes below the last line in sight.
        let mut past = false;
        let to = match self.fresh() {
            Some(l) => {
                let here = l.caret_rect(caret.line, caret.col);
                let want = x.unwrap_or(here.min.x);
                x = Some(want);
                if page {
                    let y = here.center().y + dir as f32 * (self.view_h - 40.0).max(40.0);
                    past = l.lines.get(last).is_some_and(|v| y > v.top + v.height);
                    l.at(want, y)
                } else {
                    l.vertical(caret, dir, want)
                }
            }
            None => {
                let by = if page { 20 } else { 1 };
                let shown = |l: &usize| !hidden[*l];
                let line = if dir < 0 {
                    (0..caret.line).rev().filter(shown).take(by).last()
                } else {
                    (caret.line + 1..hidden.len()).filter(shown).take(by).last()
                };
                line.map(|line| Pos::new(line, caret.col.min(model::line_len(&self.lines, line))))
            }
        };
        // Nothing further that way (a page lands on the last row it has, maybe behind the caret):
        // the note's start, or the end of what is in sight.
        let to = to.filter(|to| if dir < 0 { *to < caret } else { *to > caret });
        past |= to.is_none();
        let to = to.unwrap_or_else(|| if dir < 0 { Pos::default() } else { Pos::new(last, model::line_len(&self.lines, last)) });
        // A selection going on past that takes what is folded there too.
        let to = if extend && dir > 0 && past && last + 1 < self.lines.len() { self.end() } else { to };
        self.move_to(to, extend);
        self.pref_x = x;
    }

    /// Home and End: the visual row's ends, or the document's.
    fn home_end(&mut self, end: bool, extend: bool, doc: bool) {
        let Pos { line, col } = if extend { self.caret } else { self.in_sight(self.caret) };
        let to = if doc {
            match end {
                false => Pos::default(),
                // A selection takes what is folded too, as selecting everything does.
                true if extend => self.end(),
                true => self.in_sight(self.end()),
            }
        } else {
            let bounds = self.fresh().and_then(|l| l.row_bounds(line, col));
            let (first, last) = bounds.unwrap_or((0, model::line_len(&self.lines, line)));
            Pos::new(line, if end { last } else { first })
        };
        self.move_to(to, extend);
    }

    /// Whether the editor takes `key` with `modifiers` (see [`key`](Self::key)): exactly its
    /// own combinations, so the app's (Ctrl+Alt+arrows to move the focus, Alt+Shift+arrows
    /// to swap panes, Ctrl+PageUp/PageDown and Ctrl+Tab for tabs, …) still reach the app from
    /// a note. Where a text editor's usual keys are also the app's (Ctrl+Shift+Left/Right,
    /// tabs; Shift+Home/End/PageUp/PageDown, scrolling), a note selects text with them.
    pub fn wants(key: Key, modifiers: Modifiers) -> bool {
        let m = modifiers;
        let plain = !m.ctrl && !m.alt && !m.command && !m.mac_cmd;
        match key {
            Key::ArrowLeft | Key::ArrowRight | Key::Backspace | Key::Delete => plain || word_key(m),
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => plain,
            Key::Home | Key::End => plain || command_key(m),
            Key::Enter | Key::Tab => plain,
            Key::A | Key::Y => command_key(m) && !m.shift,
            Key::Z => command_key(m),
            _ => false,
        }
    }

    /// A key for the editor (arrows, Home/End, Enter, Backspace, Delete, Tab, Ctrl+A, …),
    /// when it [`wants`](Self::wants) it. Returns whether it used it.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if !Editor::wants(key, modifiers) {
            return false;
        }
        let m = modifiers;
        let word = word_key(m);
        let command = command_key(m);
        match key {
            Key::ArrowLeft => self.horizontal(false, m.shift, word),
            Key::ArrowRight => self.horizontal(true, m.shift, word),
            Key::ArrowUp => self.vertical(-1, m.shift, false),
            Key::ArrowDown => self.vertical(1, m.shift, false),
            Key::PageUp => self.vertical(-1, m.shift, true),
            Key::PageDown => self.vertical(1, m.shift, true),
            Key::Home => self.home_end(false, m.shift, command),
            Key::End => self.home_end(true, m.shift, command),
            Key::Backspace => self.backspace(word),
            Key::Delete => self.delete_forward(word),
            Key::Enter => self.enter(),
            Key::Tab => self.tab(m.shift),
            Key::A => {
                self.anchor = Some(Pos::default());
                self.caret = self.end();
                self.typing = false;
            }
            Key::Z if m.shift => self.redo(),
            Key::Z => self.undo(),
            Key::Y => self.redo(),
            _ => return false,
        }
        true
    }

    /// Typed text, at the caret (over the selection).
    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let one_line = !text.contains(['\n', '\r']);
        if !(self.typing && one_line && self.selection().is_none()) {
            self.checkpoint();
        }
        self.delete_selection();
        let from = self.caret.line;
        self.put_in(text);
        // A word stays open for more; a space after it closes the step.
        self.typing = one_line && !text.chars().all(char::is_whitespace);
        self.edited();
        if !one_line {
            self.show_lines(from..self.caret.line);
        }
    }

    /// Pasted text, at the caret (over the selection); newlines make lines. They split
    /// plainly, so a pasted list stays as it was.
    pub fn paste(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.checkpoint();
        self.delete_selection();
        let from = self.caret.line;
        self.put_in(text);
        self.typing = false;
        self.edited();
        self.show_lines(from..self.caret.line);
    }

    /// The selected text, if anything is selected.
    pub fn copy(&self) -> Option<String> {
        let (a, b) = self.selection()?;
        Some(model::range_text(&self.lines, a, b))
    }

    /// The selected text, taken out.
    pub fn cut(&mut self) -> Option<String> {
        let text = self.copy()?;
        self.checkpoint();
        self.delete_selection();
        self.typing = false;
        self.edited();
        Some(text)
    }

    // ---- drawing and the mouse

    /// Lay out for this frame, unless last frame's layout still fits.
    fn lay_out(&mut self, p: &Painter, width: f32, t: &Theme, focused: bool, zoom: f32) {
        let kinds = model::classify(&self.lines);
        self.settle_folds(&kinds);
        // A note being read is all rendered: there is no caret in it.
        let focused = focused && self.reading.is_none();
        let mut reveal = Reveal::new(&self.lines, &kinds, self.caret, self.selection(), focused);
        // Text stays still under a pointer that selects: what syntax shows changes on release.
        if matches!(self.drag, Drag::Text | Drag::Held)
            && let Some((last, _)) = self.view.as_ref().filter(|(k, _)| k.edits == self.edits)
        {
            reveal.inline = last.reveal.inline.clone();
        }
        let key = LayoutKey {
            edits: self.edits,
            reveal,
            folds: self.folds.rev(),
            width: width.to_bits(),
            ppp: p.ctx().pixels_per_point().to_bits(),
            colors: [t.text, t.text_bright, t.text_dim, t.accent, t.green, t.red, t.yellow, t.blue, t.magenta, t.cyan],
            zoom: zoom.to_bits(),
        };
        // Code colours that have arrived since the last layout are shown by a new one.
        let arrived = self.highlights.poll();
        if !arrived && self.view.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let layout = view::layout(p, &self.lines, &kinds, &key.reveal, &self.folds, t, width, zoom, &mut self.highlights);
        self.view = Some((key, layout));
    }

    fn layout(&self) -> Option<&Layout> {
        self.view.as_ref().map(|(_, l)| l)
    }

    fn select_word(&mut self, pos: Pos) {
        let word = model::word_at(&self.lines[pos.line], pos.col);
        self.anchor = Some(Pos::new(pos.line, word.start)).filter(|_| !word.is_empty());
        self.caret = Pos::new(pos.line, word.end);
        self.typing = false;
    }

    /// The mouse (and finger) for this frame: a press places the caret (or catches a checkbox), moving
    /// with it down selects, a double-click selects a word, a click on a box ticks it. A
    /// finger scrolls instead of selecting: a tap places the caret, a long press takes a word.
    /// Returns whether the text changed.
    fn mouse(&mut self, ui: &Ui, rect: Rect, resp: &egui::Response) -> bool {
        if self.copy.swallows() || self.reading_mouse(ui, rect, resp) {
            return false;
        }
        let Some(left) = self.layout().map(|l| l.left) else { return false };
        if ui.input(|i| i.multi_touch().is_some()) {
            // A pinch selects nothing and moves no caret; a drag that was going ends.
            self.drag = Drag::None;
            return false;
        }
        let to_col = |pos: egui::Pos2, scroll: f32| Vec2::new(pos.x - rect.left() - left, pos.y - rect.top() + scroll);
        let (pointer, pressed, down, shift, touching) = ui.input(|i| {
            (i.pointer.interact_pos(), i.pointer.button_pressed(PointerButton::Primary), i.pointer.primary_down(), i.modifiers.shift, i.any_touches())
        });
        // A tap's release has no pointer left on some frames: the response kept where it was.
        let pointer = resp.interact_pointer_pos().or(pointer);
        let at = pointer.map(|p| to_col(p, self.scroll.pos));
        let hit = at.and_then(|a| self.layout().and_then(|l| l.hit(a)));
        // Where a line is on screen, and at what zoom.
        let place = |line: usize| self.layout().and_then(|l| Some((rect.top() + l.lines.get(line)?.top - self.scroll.pos, l.zoom)));
        self.fold_click = self.fold_click.filter(|c| {
            (c.pane, c.edits, c.folds) == (rect, self.edits, self.folds.rev())
                && place(c.line).is_some_and(|(top, zoom)| (top - c.top).abs() < 0.5 && zoom == c.zoom)
                && pointer.is_none_or(|p| p.distance(c.at) <= touch::CLICK_REACH)
        });
        let hit = self.fold_click.filter(|_| pointer.is_some()).map(|c| Hit::Fold(c.line)).or(hit);
        self.hover_line = hit.filter(|_| resp.hovered()).map(|h| match h {
            Hit::Box(line) | Hit::Fold(line) | Hit::Dots(line) => line,
            Hit::Text(pos) => pos.line,
        });
        if resp.hovered() {
            let icon = if matches!(hit, Some(Hit::Box(_) | Hit::Fold(_) | Hit::Dots(_))) { CursorIcon::PointingHand } else { CursorIcon::Text };
            ui.ctx().set_cursor_icon(icon);
        }
        let mut changed = false;
        self.pressed = self.pressed.filter(|(_, edits)| *edits == self.edits);
        if pressed && resp.hovered() {
            self.pressed_at(pointer);
            self.pressed = hit.map(|h| (h, self.edits));
            self.click_from(ui.input(|i| i.time), pointer, hit);
            match hit {
                _ if touching => self.drag = Drag::Finger,
                Some(Hit::Box(_) | Hit::Fold(_) | Hit::Dots(_)) => self.drag = Drag::Box,
                Some(Hit::Text(pos)) => {
                    self.drag = Drag::Text;
                    self.move_to(pos, shift);
                    // A Shift+click that selected asks for the menu, as a drag does.
                    if shift && self.has_selection() {
                        self.mark_dragged();
                    }
                }
                None => {}
            }
        } else if self.drag == Drag::Text && down && self.moved_past(pointer, touch::DRAG_SLOP) {
            let to = at.and_then(|a| self.layout().and_then(|l| l.at(a.x, a.y)));
            if let Some(to) = to.filter(|to| *to != self.caret) {
                self.move_to(to, true);
                self.mark_dragged();
            }
        } else if self.drag == Drag::Held && down {
            self.hold_drag(ui, rect, at, pointer);
        } else if self.drag == Drag::Finger && (crate::ui::hold::pressed_and_held(resp) || resp.long_touched()) {
            // A long press selects the word under the finger, and the rest of the touch is
            // not a scroll.
            self.hold_start(hit, at, pointer);
            self.scroll.pan.ignore();
            self.drag = Drag::Held;
        }
        let on = self.pressed.map(|(h, _)| h);
        if resp.double_clicked()
            && on.is_some()
            && let Some(pos) = self.click_pos(hit)
        {
            self.select_word(pos);
        } else if resp.clicked()
            && self.drag == Drag::Finger
            && let Some(Hit::Text(pos)) = on
        {
            self.move_to(pos, false);
        }
        self.clicks(resp, hit, touching);
        if resp.clicked()
            && matches!(self.drag, Drag::Box | Drag::Finger)
            && let Some(Hit::Box(line)) = on
        {
            let before = self.snapshot();
            if model::toggle_task(&mut self.lines, line) {
                self.push_undo(before);
                self.typing = false;
                self.changed = true;
                self.edits += 1;
                changed = true;
            }
        }
        if resp.clicked()
            && matches!(self.drag, Drag::Box | Drag::Finger)
            && let Some(Hit::Fold(line) | Hit::Dots(line)) = on
        {
            let place = self.layout().and_then(|l| Some((rect.top() + l.lines.get(line)?.top - self.scroll.pos, l.zoom)));
            self.toggle_fold(line);
            let (edits, folds) = (self.edits, self.folds.rev());
            self.fold_click = pointer.filter(|_| matches!(on, Some(Hit::Fold(_)))).zip(place).map(|(at, (top, zoom))| FoldClick {
                at,
                line,
                top,
                pane: rect,
                zoom,
                edits,
                folds,
            });
        }
        self.claim_gesture(ui.ctx());
        if !down {
            self.lifted();
            self.drag = Drag::None;
            self.pressed = None;
        }
        changed
    }

    /// Draw the editor into `rect` (scrolling inside it) and handle the mouse there: clicks
    /// place the caret, a click on a checkbox ticks it.
    pub fn show(&mut self, ui: &Ui, painter: &Painter, rect: Rect, args: EditorArgs) -> EditorOutput {
        let _ = args.animate; // the scroll's easing follows the app's setting itself
        let t = args.theme;
        let zoom = args.zoom;
        let p = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
        self.view_h = rect.height();
        let resp = ui.interact(rect, args.id, Sense::click_and_drag());
        let anchor = self.zoom_anchor(ui, rect, zoom);
        self.lay_out(&p, rect.width(), t, args.focused, zoom);
        if let Some((pos, dy)) = anchor {
            self.keep_anchored(rect, pos, dy);
        }
        self.copy_buttons(ui, rect, args.touch, &resp);
        let changed = self.mouse(ui, rect, &resp);
        self.lay_out(&p, rect.width(), t, args.focused, zoom);
        let room = self.follow_reading(ui, rect);
        let Some((_, lay)) = &self.view else { return EditorOutput::default() };
        let reveal = std::mem::take(&mut self.reveal_caret).then(|| {
            let r = lay.caret_rect(self.caret.line, self.caret.col);
            r.min.y - 12.0..r.max.y + 12.0
        });
        // A zoom keeps its anchor in place, and a pinch's fingers scroll nothing.
        let reveal = reveal.filter(|_| anchor.is_none());
        if ui.input(|i| i.multi_touch().is_some()) {
            self.scroll.pan.ignore();
        }
        self.scroll.update(ui, rect, lay.height + room, reveal);
        let origin = egui::Pos2::new(rect.left() + lay.left, rect.top() - self.scroll.pos);
        let editing = args.focused && self.reading.is_none();
        let selection = if editing { self.selection() } else { None };
        let caret = editing.then_some(self.caret);
        self.paint_reading_marks(&p, origin, t);
        view::paint(&p, lay, origin, t, selection, caret, Arrows { hover: self.hover_line, touch: args.touch && self.reading.is_none() });
        self.paint_reading_word(&p, origin, t);
        self.paint_copy_buttons(&p, origin, t);
        self.scroll.scrollbar(ui, &p, rect, args.id.with("scrollbar"), lay.height + room);
        self.note_selection_rect(rect, origin, args.focused);
        EditorOutput { changed, blinks: false, menu: self.touch.menu.take() }
    }

    /// When `zoom` differs from the last layout's: the char to keep in place and where its row's top
    /// is below the top of `rect`. It is under the pinch's centre when two fingers are down inside
    /// `rect`, else the caret when that is on screen, else the char at the top of the view.
    fn zoom_anchor(&self, ui: &Ui, rect: Rect, zoom: f32) -> Option<(Pos, f32)> {
        let (key, lay) = self.view.as_ref()?;
        if key.zoom == zoom.to_bits() {
            return None;
        }
        let pinch = ui.input(|i| i.multi_touch()).map(|m| m.center_pos).filter(|c| rect.contains(*c));
        if let Some(c) = pinch {
            let pos = lay.at(0.0, self.scroll.pos + c.y - rect.top())?;
            return Some((pos, lay.caret_rect(pos.line, pos.col).min.y - self.scroll.pos));
        }
        let caret_dy = lay.caret_rect(self.caret.line, self.caret.col).min.y - self.scroll.pos;
        if (0.0..rect.height()).contains(&caret_dy) {
            return Some((self.caret, caret_dy));
        }
        let pos = lay.at(0.0, self.scroll.pos)?;
        Some((pos, lay.caret_rect(pos.line, pos.col).min.y - self.scroll.pos))
    }

    /// Scroll so that `pos` sits `dy` below the top of `rect` again, in the new layout.
    fn keep_anchored(&mut self, rect: Rect, pos: Pos, dy: f32) {
        let Some((_, lay)) = &self.view else { return };
        let top = lay.caret_rect(pos.line, pos.col).min.y;
        let max = ScrollView::max_offset(lay.height, rect.height());
        self.scroll.set((top - dy).clamp(0.0, max));
    }
}

/// The modifier that moves a word at a time: Ctrl, with Shift or not, or Alt without it
/// (Alt+Shift+arrows swap panes); Option on macOS.
fn word_key(m: Modifiers) -> bool {
    match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => (m.ctrl && !m.alt || m.alt && !m.ctrl && !m.shift) && !m.mac_cmd,
        crate::platform::ShortcutStyle::Cmd => m.alt && !m.ctrl && !m.mac_cmd,
    }
}

/// The command modifier (Ctrl, Cmd on macOS), with nothing else but Shift.
fn command_key(m: Modifiers) -> bool {
    match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => m.ctrl && !m.alt && !m.mac_cmd,
        crate::platform::ShortcutStyle::Cmd => m.mac_cmd && !m.alt && !m.ctrl,
    }
}
