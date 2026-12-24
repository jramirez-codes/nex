//! Opening links: Ctrl+click (Cmd+click on macOS), as in the terminal, or a finger's tap. A plain
//! click is the editor's, and places the caret.

use egui::{CursorIcon, Pos2, Response, Ui, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::input::mouse::Drag;
use crate::project_notes::editor::input::touch::CLICK_REACH;
use crate::project_notes::editor::model::links;

/// What opening links keeps between frames.
#[derive(Default)]
pub struct Links {
    /// The address of the link the finger went down on.
    pressed: Option<String>,
    /// Where the last click or tap was.
    clicked: Option<Pos2>,
    /// The address to open, taken by [`Editor::show`]'s output.
    pub open: Option<String>,
}

impl Editor {
    /// What the link at `at` (column coordinates) opens.
    pub(in crate::project_notes::editor) fn link_under(&self, at: Vec2) -> Option<String> {
        let lay = self.layout()?;
        let (line, cols) = lay.link_at(at)?;
        let address = links::opens_at(self.lines.get(line)?, cols)?;
        // In a cell, a `|` is written `\|`.
        Some(if lay.lines[line].table.is_some() { address.replace("\\|", "|") } else { address })
    }

    /// The mouse over the text at `at`, its button `pressed` this frame: with Ctrl (Cmd) held, a
    /// link shows the hand and a press opens it. True when the press is a link's, up to its
    /// release: it moves no caret and selects nothing.
    pub(super) fn link_click(&mut self, ui: &Ui, resp: &Response, at: Option<Vec2>, pressed: bool) -> bool {
        if self.drag == Drag::Link && !pressed {
            if resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            return true;
        }
        let idle = pressed || self.drag == Drag::None;
        if !idle || !resp.hovered() || !ui.input(|i| i.modifiers.command && !i.any_touches()) {
            return false;
        }
        let Some(address) = at.and_then(|a| self.link_under(a)) else { return false };
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        if pressed {
            self.links.open = Some(address);
            self.drag = Drag::Link;
            self.pressed = None;
        }
        pressed
    }

    /// A finger went down on the text at `at` (`None`: on something else, or it was the mouse).
    /// Remember the link there, unless the press only stops a fling, or closes the edit menu over a
    /// selection in sight.
    pub(super) fn link_press(&mut self, ui: &Ui, at: Option<Vec2>) {
        let free = !self.scroll.pan.flinging(ui.ctx()) && self.selection_rect().is_none();
        self.links.pressed = at.filter(|_| free).and_then(|a| self.link_under(a));
    }

    /// Open the link that was tapped, if this frame ends a tap (at `screen`) on one; the caret then
    /// stays where it is. A double tap still takes the word, but egui also calls two quick taps in
    /// different places one, and the second of those is a tap of its own.
    pub(super) fn link_tap(&mut self, resp: &Response, screen: Option<Pos2>) -> bool {
        if !resp.clicked() {
            return false;
        }
        let before = std::mem::replace(&mut self.links.clicked, screen);
        let same_place = before.zip(screen).is_some_and(|(a, b)| a.distance(b) <= CLICK_REACH);
        let again = same_place && (resp.double_clicked() || resp.triple_clicked());
        if again || self.drag != Drag::Finger || self.pressed.is_none() {
            return false;
        }
        self.links.open = self.links.pressed.take();
        self.links.open.is_some()
    }
}
