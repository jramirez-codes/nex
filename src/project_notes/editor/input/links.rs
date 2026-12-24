//! Opening links: Ctrl+click (Cmd+click on macOS), as in the terminal, or a finger's tap. A plain
//! click is the editor's, and places the caret.

use egui::{CursorIcon, Pos2, Response, Ui, Vec2};

use crate::app::press::HOLD;
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::input::mouse::Drag;
use crate::project_notes::editor::model::{links, table};
use crate::ui::motion::touch_pan::SLOP;

/// What opening links keeps between frames.
#[derive(Default)]
pub struct Links {
    /// The address of the link the finger went down on.
    pressed: Option<String>,
    /// When the finger went down.
    pressed_at: f64,
    /// Where the last click or tap was, and when it ended.
    clicked: Option<(Pos2, f64)>,
    /// The address to open, taken by [`Editor::show`]'s output.
    pub open: Option<String>,
    /// This frame's [`EditorArgs::ctrl`](crate::project_notes::editor::EditorArgs::ctrl).
    pub ctrl: bool,
}

impl Editor {
    /// What the link at `at` (column coordinates) opens.
    pub(in crate::project_notes::editor) fn link_under(&self, at: Vec2) -> Option<String> {
        let lay = self.layout()?;
        // A table the caret is in shows its source, where nothing is parsed.
        let (line, cols) = match lay.table_source_at(at) {
            Some((line, col)) => (line, table::link_in_source(self.lines.get(line)?, col)?),
            None => lay.link_at(at)?,
        };
        let address = links::opens_at(self.lines.get(line)?, cols)?;
        // In a cell, a `|` is written `\|`.
        Some(if lay.lines[line].kind.is_table() { address.replace("\\|", "|") } else { address })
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
    /// Remember the link there while Ctrl is armed (a phone's Ctrl+click), unless the press only
    /// stops a fling, or closes the edit menu over a selection in sight.
    pub(super) fn link_press(&mut self, ui: &Ui, at: Option<Vec2>) {
        let free = self.links.ctrl && !self.scroll.pan.flinging(ui.ctx()) && self.selection_rect().is_none();
        self.links.pressed_at = ui.input(|i| i.time);
        self.links.pressed = at.filter(|_| free).and_then(|a| self.link_under(a));
    }

    /// Open the link that was tapped, if this frame ends a tap (at `screen`) on one; the caret then
    /// stays where it is. A double tap still takes the word: its second tap opens nothing.
    pub(super) fn link_tap(&mut self, ui: &Ui, resp: &Response, screen: Option<Pos2>) -> bool {
        // (Every frame, to know of a finger that left and came back.)
        let still = self.drag == Drag::Finger && !self.moved_past(screen, SLOP);
        let (now, landed, released, down) =
            ui.input(|i| (i.time, i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down()));
        // A slow frame can hold one finger's lift and the next one's press: that lift is no tap of the
        // finger that is down now.
        if landed && down {
            return false;
        }
        let quick = ui.ctx().options(|o| o.input_options.max_double_click_delay);
        // egui takes a finger that rolls a few points for a drag. To the rest of the app it is a tap
        // until it has moved far enough to scroll, or been down long enough to select.
        let rolled = still && released && !landed && now - self.links.pressed_at < HOLD;
        if !resp.clicked() && !rolled {
            return false;
        }
        let before = self.links.clicked;
        let again = before.zip(screen).is_some_and(|((p, at), to)| p.distance(to) <= SLOP && now - at < quick);
        if !again && self.drag == Drag::Finger && self.pressed.is_some() {
            self.links.open = self.links.pressed.take();
        }
        let opened = self.links.open.is_some();
        // A rolled tap that did nothing (it stopped a fling, say) is not the first of two.
        if resp.clicked() || opened || again {
            self.links.clicked = screen.map(|p| (p, now));
        }
        opened
    }
}
