//! The host notices floating over the list: a drag on one that turns sideways is a swipe
//! ([`Swipe`]), one swiped far enough is flung away, and [`AgentsPane::float_notes`] takes their
//! clicks, swipes and closes and draws them over the rows.

use std::borrow::Borrow;

use egui::{Painter, Sense, Vec2};

use crate::agents::AgentsPane;
use crate::agents::view::Frame;
use crate::agents::view::paint::{NotesLaid, paint_notes};
use crate::ui::notice;

/// A notice's key (its host's), typed so it isn't mixed up with other strings. Borrows as
/// a `str`, so maps keyed by it are looked up by the notice's own `key`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::agents) struct NoticeKey(String);

impl NoticeKey {
    pub(super) fn of(n: &notice::Notice) -> NoticeKey {
        NoticeKey(n.key.clone())
    }
}

impl Borrow<str> for NoticeKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for NoticeKey {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

/// How far a drag on a notice goes before its direction decides whether it's a swipe
/// (sideways) or the list's scroll (up or down), as [`crate::ui::touch_pan::TouchPan`] does.
pub(super) const SWIPE_SLOP: f32 = 8.0;

/// A drag that started on a notice.
pub(super) struct Swipe {
    /// The notice's key.
    pub(super) key: NoticeKey,
    /// How far sideways the pointer has gone since the press (points).
    pub(super) dx: f32,
    /// Once past [`SWIPE_SLOP`]: sideways (a swipe) or not (left to the list).
    pub(super) sideways: Option<bool>,
}

impl Swipe {
    /// The swipe moving the notice `key` sideways, if this is one.
    pub(super) fn of(&self, key: &NoticeKey) -> Option<f32> {
        (self.key == *key && self.sideways == Some(true)).then_some(self.dx)
    }
}

impl AgentsPane {
    /// The notices over the list: their clicks (registered after the rows', so they win),
    /// swipes and closes, then drawn over what the list drew, so their glass takes it in.
    pub(super) fn float_notes(&mut self, f: &Frame, painter: &Painter, notes: &NotesLaid) {
        let ui = f.ui;
        let ctx = ui.ctx();
        let time = |t: f32| if f.animate { t } else { 0.0 };
        let mut looks = Vec::with_capacity(notes.items.len());
        for (n, _, r, presence) in &notes.items {
            let key = &NoticeKey::of(n);
            // Swiped away, then back saying something else: it's at rest again.
            if self.view.flung.get(key).is_some_and(|(_, was)| was != n) {
                self.view.flung.remove(key);
            }
            let mut close = None;
            // A notice still coming or going takes no clicks.
            if *presence >= 1.0 {
                let body = ui.interact(r.intersect(f.clip), f.id(("notice", key)), Sense::click_and_drag());
                close = f.interact(notice::close_rect(*r, &notes.style), ("notice-close", key));
                if body.dragged() {
                    // From the press: the first clear direction decides, so a drag up or down
                    // that starts on a notice still scrolls the list.
                    let d = ui.input(|i| i.pointer.interact_pos().zip(i.pointer.press_origin()).map(|(p, o)| p - o)).unwrap_or_default();
                    let s = self.view.swipe.get_or_insert_with(|| Swipe { key: key.clone(), dx: 0.0, sideways: None });
                    if s.key == *key {
                        if s.sideways.is_none() && d.length() > SWIPE_SLOP {
                            s.sideways = Some(d.x.abs() > d.y.abs());
                        }
                        if s.sideways == Some(true) {
                            s.dx = d.x;
                        }
                    }
                }
                if body.drag_stopped()
                    && let Some(dx) = self.view.swipe.take_if(|s| s.key == *key).and_then(|s| s.of(key))
                    && dx.abs() > notice::SWIPE_DISMISS * r.width()
                {
                    self.view.flung.insert(key.clone(), (dx, n.clone()));
                    self.view.notices.dismiss(n, f.time);
                    ctx.request_repaint();
                }
                if close.as_ref().is_some_and(|c| c.clicked()) {
                    self.view.notices.dismiss(n, f.time);
                    ctx.request_repaint();
                }
            }
            let hovered = close.as_ref().is_some_and(|c| c.hovered());
            if let Some(c) = close {
                c.on_hover_cursor(egui::CursorIcon::PointingHand);
            }
            let close_hover = ctx.animate_bool_with_time(f.id(("notice-close-hover", key)), hovered, time(0.12));
            let (target, secs) = match (self.view.swipe.as_ref().and_then(|s| s.of(key)), self.view.flung.get(key)) {
                (Some(dx), _) | (None, Some(&(dx, _))) => (dx, 0.0),
                _ => (0.0, time(0.15)),
            };
            let swipe = ctx.animate_value_with_time(f.id(("notice-swipe", key)), target, secs);
            if swipe != target {
                ctx.request_repaint();
            }
            looks.push(notice::Look { presence: *presence, swipe, close_hover });
        }
        // A swiped-away notice is kept only while it's still shown.
        self.view.flung.retain(|k, _| notes.items.iter().any(|(n, ..)| *k == *n.key));
        // A drag is over once nothing is down, or once its notice is gone, wherever it let go
        // (a notice fading takes no input, so its own release may never come).
        let down = ui.input(|i| i.pointer.any_down());
        if self.view.swipe.as_ref().is_some_and(|s| !down || !notes.items.iter().any(|(n, ..)| s.key == *n.key)) {
            self.view.swipe = None;
        }
        let closes = paint_notes(f, painter, notes, &looks);
        for (((n, _, r, _), look), close) in notes.items.iter().zip(&looks).zip(closes) {
            self.view.drawn_notes.push((NoticeKey::of(n), r.translate(Vec2::new(look.swipe, 0.0)), close));
        }
    }
}
