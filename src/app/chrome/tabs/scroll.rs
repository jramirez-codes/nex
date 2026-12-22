//! The title-bar tabs' sideways scroll on phones: [`TabScroll`].

use crate::ui::motion::{fling::Fling, glide};

/// How fast the scroll eases to the tab being brought into view, per second.
const REVEAL_RATE: f32 = 14.0;

/// Title-bar tabs that keep one width, [`SCROLL_TABS_ACROSS`](super::slots::SCROLL_TABS_ACROSS) to the track, and swipe
/// sideways like a scroll view with no scroll bar (`platform::WINDOW.scroll_tabs`). A swipe
/// flings on after the finger lifts; a long press then drag reorders instead; and a newly
/// shown tab scrolls into view.
pub(in crate::app) struct TabScroll {
    pub(in crate::app) on: bool,
    /// How far the tabs are scrolled, in points from the first tab.
    pub(in crate::app) offset: f32,
    /// The finger's speed while it swipes, in points a second (positive scrolls toward later
    /// tabs): what the fling starts at.
    velocity: f32,
    /// Scrolling on after a swipe (`ui::motion::fling::Fling`, as every list does).
    fling: Option<Fling>,
    /// Easing toward this offset to bring the active tab into view.
    target: Option<f32>,
    /// A swipe is underway (the finger is down and moved off a tab).
    pub(super) swiping: bool,
    /// The drag under way began with a long press: it moves the tab instead.
    pub(super) reordering: bool,
    /// The tab last brought into view (by uid), and the layout it was brought into view in
    /// (tab count, tab width): a new tab, or the strip laid out again (the window reaching
    /// its size at launch), brings the active tab into view again.
    revealed: Option<(u64, usize, u32)>,
}

impl TabScroll {
    pub(in crate::app) fn new(on: bool) -> Self {
        TabScroll { on, offset: 0.0, velocity: 0.0, fling: None, target: None, swiping: false, reordering: false, revealed: None }
    }

    /// Advances the scroll one frame, with slots `width` apart, `max` the furthest it goes
    /// and `view` the track's inner width, and returns the offset. `active` is the shown
    /// tab's slot and uid.
    pub(super) fn advance(&mut self, ctx: &egui::Context, width: f32, view: f32, max: f32, tabs: usize, active: Option<(usize, u64)>) -> f32 {
        let animate = glide::animations(ctx);
        let (down, delta, speed, dt) = ctx.input(|i| (i.pointer.primary_down(), i.pointer.delta().x, i.pointer.velocity().x, i.stable_dt.min(0.1)));
        if let Some((slot, uid)) = active
            && self.revealed != Some((uid, tabs, width.to_bits()))
        {
            self.revealed = Some((uid, tabs, width.to_bits()));
            let left = slot as f32 * width;
            let to = if left < self.offset {
                Some(left)
            } else if left + width > self.offset + view {
                Some(left + width - view)
            } else {
                None
            };
            if let Some(to) = to {
                self.fling = None;
                if animate { self.target = Some(to) } else { self.offset = to }
            }
        }
        if self.swiping {
            if down {
                self.offset -= delta;
                self.velocity = -speed;
                self.target = None;
            } else {
                self.swiping = false;
                self.fling = Fling::start(ctx, self.velocity);
            }
        } else if let Some(to) = self.target {
            self.offset += (to - self.offset) * (dt * REVEAL_RATE).min(1.0);
            if (to - self.offset).abs() < 0.5 {
                self.offset = to;
                self.target = None;
            }
            ctx.request_repaint();
        } else if let Some(fling) = &mut self.fling {
            self.offset += fling.step(ctx, dt);
            if fling.done() {
                self.fling = None;
            }
        }
        if !down {
            self.reordering = false;
        }
        let clamped = self.offset.clamp(0.0, max);
        if clamped != self.offset {
            self.offset = clamped;
            self.fling = None;
        }
        self.offset
    }
}
