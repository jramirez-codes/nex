//! What keeps a button waiting though it hasn't moved: something on top of it, and a press that
//! was for something else (on whatever was there, or one that only closed the edit menu).

use egui::{Order, Pos2, Rect, Response, Ui, Vec2};

use super::CALM;
use crate::project_notes::editor::Editor;
use crate::ui::overlays::painted;

/// The presses that weren't a button's to take.
#[derive(Default)]
pub(super) struct Held {
    /// One is still down.
    down: bool,
    /// When the last one was down, by egui's clock.
    at: Option<f64>,
    /// Whether the Reading bar was up: it comes and goes without a press, too.
    reading: bool,
}

impl Held {
    pub(super) fn press(&mut self, now: f64) {
        (self.down, self.at) = (true, Some(now));
    }

    /// The pointer is `down` or up: a held press that has ended counts until now.
    pub(super) fn pointer(&mut self, down: bool, now: f64) {
        if self.down {
            self.at = Some(now);
            self.down = down;
        }
    }

    /// Whether the last one was too recent for a button to take a press.
    pub(super) fn holds(&self, now: f64) -> bool {
        self.at.is_some_and(|at| now - at < CALM)
    }
}

/// Points all over `r`, close enough together that nothing big enough to press fits between.
fn points(r: Rect) -> impl Iterator<Item = Pos2> {
    const APART: f32 = 6.0;
    let r = r.shrink(1.0);
    let steps = |span: f32| (span / APART).ceil().max(1.0) as usize;
    let (nx, ny) = (steps(r.width()), steps(r.height()));
    (0..=nx).flat_map(move |x| (0..=ny).map(move |y| r.min + r.size() * Vec2::new(x as f32 / nx as f32, y as f32 / ny as f32)))
}

impl Editor {
    /// Which buttons have something on top: a window over the note (a menu, a dialog, a popup)
    /// anywhere on them, something painted there without one (a toast, see `painted`), or
    /// whatever has the pointer there instead of the editor. One that just
    /// came free starts its calm time over, as does every one when the Reading bar comes or goes.
    /// One outside `pane` isn't looked at, and counts as covered until it comes into it.
    pub(super) fn note_covered(&mut self, ui: &Ui, pane: Rect, resp: &Response) {
        let now = ui.input(|i| i.time);
        let elsewhere = ui.input(|i| i.pointer.hover_pos()).filter(|_| !resp.hovered());
        let reading = self.reading().is_some();
        let turned = std::mem::replace(&mut self.buttons.held.reading, reading) != reading;
        let painted = painted::rects(ui.ctx());
        for s in &mut self.buttons.shown {
            let windowed = |p| ui.ctx().layer_id_at(p).is_some_and(|l| l != ui.layer_id() && l.order > Order::Background);
            let covered = !pane.intersects(s.rect)
                || painted.iter().any(|r| r.intersects(s.rect.shrink(1.0)))
                || elsewhere.is_some_and(|p| s.rect.contains(p))
                || points(s.rect).any(windowed);
            if turned || (s.covered && !covered) {
                s.since = now;
            }
            s.covered = covered;
        }
    }
}
