//! Where the tabs sit this frame ([`TabSlots`]), and laying them out in the title bar's or
//! sidebar's track.

use egui::{Pos2, Rect, Ui, Vec2};

use crate::app::App;
use crate::app::workspace::tabs::tab_set::Shown;
use crate::ui::surfaces::paint;

use super::{MAX_TAB_WIDTH, MIN_TAB_WIDTH, TAB_HEIGHT, TRACK_PAD};

/// Tabs across the track when they keep one width and swipe ([`TabScroll`](super::TabScroll)):
/// the half tab peeking out at the edge shows there are more.
pub(super) const SCROLL_TABS_ACROSS: f32 = 2.5;

/// Where the tabs sit this frame: `shown` slots of `size`, starting at `origin` and running
/// right (title bar) or down (sidebar).
pub(in crate::app) struct TabSlots {
    origin: Pos2,
    size: Vec2,
    pub(super) vertical: bool,
    pub(super) shown: usize,
    /// Position of the active pill, in slots (it glides between them). `-1.0` is the
    /// Files label, so the pill glides between it and the tabs too.
    pub(in crate::app::chrome) pill: Option<f32>,
    /// Slots left by closing tabs, still closing up: `(index, fraction of a slot)`. Tabs from
    /// `index` on are pushed along by that much.
    gaps: Vec<(usize, f32)>,
    /// The pill as painted this frame, if it is somewhere other than `pill` (mid close).
    pub(in crate::app::chrome) pill_shape: Option<Rect>,
    /// The track, when the tabs scroll inside it: tabs are painted and hit only within it.
    pub(in crate::app::chrome) clip: Option<Rect>,
}

impl TabSlots {
    pub(super) fn rect(&self, slot: f32) -> Rect {
        let step = if self.vertical { Vec2::new(0.0, self.size.y) } else { Vec2::new(self.size.x, 0.0) };
        // Fractional slots (the gliding pill) ease across a gap rather than jumping it.
        let held: f32 = self.gaps.iter().map(|&(i, f)| f * (slot - i as f32 + 1.0).clamp(0.0, 1.0)).sum();
        Rect::from_min_size(self.origin + step * (slot + held), self.size)
    }

    /// The slot under `pos` (along the strip's direction).
    pub(super) fn slot_at(&self, pos: Pos2) -> usize {
        let (along, end) = if self.vertical { (pos.y, Rect::bottom as fn(&Rect) -> f32) } else { (pos.x, Rect::right as fn(&Rect) -> f32) };
        (0..self.shown).find(|&k| along < end(&self.rect(k as f32))).unwrap_or(self.shown - 1)
    }

    /// Whether the pill covers the separator at `at` (along the strip), just after slot
    /// `boundary - 1`.
    pub(super) fn pill_covers(&self, boundary: f32, at: f32) -> bool {
        match self.pill_shape {
            Some(p) if self.vertical => at > p.top() - 1.0 && at < p.bottom() + 1.0,
            Some(p) => at > p.left() - 1.0 && at < p.right() + 1.0,
            None => self.pill.is_some_and(|p| boundary > p - 0.05 && boundary < p + 1.05),
        }
    }

    /// Where the pill is this frame. Between the Files label (`-1.0`) and the first tab it
    /// morphs from the label's rect into the slot's.
    pub(in crate::app) fn pill_rect(&self, label: Rect) -> Option<Rect> {
        let p = self.pill?;
        Some(if p >= 0.0 { self.rect(p) } else { label.lerp_towards(&self.rect(0.0), p + 1.0) })
    }
}

impl App {
    /// Lays out the terminal tabs in a recessed segmented-control style track between `x`
    /// and `right`, paints the track, and advances the pill toward the active tab (or the
    /// Files label).
    /// Slots left by closing tabs count as part-tabs while they close up, so the other tabs
    /// widen and the track narrows smoothly.
    pub(in crate::app::chrome) fn horizontal_tab_slots(&mut self, ui: &Ui, x: f32, right: f32, cy: f32, now: f64) -> TabSlots {
        let gaps: Vec<(usize, f32)> = self.chrome.strip.tab_ghosts.iter().map(|g| (g.index, g.frame(now).gap)).filter(|&(_, f)| f > 0.0).collect();
        let held: f32 = gaps.iter().map(|&(_, f)| f).sum();
        let n = self.tabs.len();
        let avail = (right - x - 2.0 * TRACK_PAD).max(MIN_TAB_WIDTH);
        if self.chrome.strip.scroll.on {
            return self.scrolling_tab_slots(ui, x, cy, avail, held, gaps);
        }
        let width = (avail / (n as f32 + held).max(1.0)).clamp(MIN_TAB_WIDTH, MAX_TAB_WIDTH);
        let visible = ((avail / width - held).floor() as usize).clamp(1, n.max(1));
        let across = (visible.min(n) as f32 + held).max(1.0).min(avail / width);
        let track = Rect::from_min_size(
            Pos2::new(x, cy - TAB_HEIGHT / 2.0 - TRACK_PAD),
            Vec2::new(width * across + 2.0 * TRACK_PAD, TAB_HEIGHT + 2.0 * TRACK_PAD),
        );
        let mut slots = self.tab_track(ui, track, Vec2::new(width, TAB_HEIGHT), visible, false);
        slots.gaps = gaps;
        slots
    }

    /// [`horizontal_tab_slots`](Self::horizontal_tab_slots) with tabs of one width, two and a
    /// half to the `avail`-wide track, all of them laid out and scrolled by [`TabScroll`](super::TabScroll).
    fn scrolling_tab_slots(&mut self, ui: &Ui, x: f32, cy: f32, avail: f32, held: f32, gaps: Vec<(usize, f32)>) -> TabSlots {
        let n = self.tabs.len();
        let width = avail / SCROLL_TABS_ACROSS;
        let max = (width * (n as f32 + held) - avail).max(0.0);
        let active = self.tabs.shown_tab().map(|i| (i, self.tabs[i].uid));
        let offset = self.chrome.strip.scroll.advance(ui.ctx(), width, avail, max, n, active);
        let across = (n as f32 + held).clamp(1.0, SCROLL_TABS_ACROSS);
        let track = Rect::from_min_size(
            Pos2::new(x, cy - TAB_HEIGHT / 2.0 - TRACK_PAD),
            Vec2::new(width * across + 2.0 * TRACK_PAD, TAB_HEIGHT + 2.0 * TRACK_PAD),
        );
        let mut slots = self.tab_track(ui, track, Vec2::new(width, TAB_HEIGHT), n, false);
        slots.origin.x -= offset;
        slots.gaps = gaps;
        slots.clip = Some(track.shrink(1.0));
        slots
    }

    /// Paints `track` (holding `visible` slots of `size`) and advances the pill toward the
    /// active tab, or the Files label.
    pub(in crate::app) fn tab_track(&mut self, ui: &Ui, track: Rect, size: Vec2, visible: usize, vertical: bool) -> TabSlots {
        let ctx = ui.ctx().clone();
        paint::tab_track(ui.painter(), track, self.cfg.background, self.cfg.background_opacity);
        let shown = visible.min(self.tabs.len());
        let target = match self.tabs.shown() {
            Some(Shown::Home) => Some(-1.0),
            Some(Shown::Tab(i)) => (i < shown).then_some(i as f32),
            None => None,
        };
        // While the active tab closes, the pill's path is the close animation's: be at the
        // new tab already when it hands back.
        let folding = self.chrome.strip.tab_ghosts.iter().any(|g| g.drawn.active);
        let pill = target.map(|t| {
            if folding {
                self.chrome.strip.pill_glide.snap(&ctx, t);
                t
            } else {
                self.chrome.strip.pill_glide.value(&ctx, t)
            }
        });
        let origin = track.min + Vec2::splat(TRACK_PAD);
        TabSlots { origin, size, vertical, shown, pill, gaps: Vec::new(), pill_shape: None, clip: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(gaps: Vec<(usize, f32)>) -> TabSlots {
        TabSlots { origin: Pos2::ZERO, size: Vec2::new(100.0, 30.0), vertical: false, shown: 3, pill: None, gaps, pill_shape: None, clip: None }
    }

    #[test]
    fn closing_gap_pushes_later_tabs_along() {
        let s = slots(vec![(1, 0.5)]);
        assert_eq!(s.rect(0.0).left(), 0.0);
        assert_eq!(s.rect(1.0).left(), 150.0);
        assert_eq!(s.rect(2.0).left(), 250.0);
        // The pill eases across the gap instead of jumping it.
        assert_eq!(s.rect(0.5).left(), 75.0);
    }

    #[test]
    fn slot_at_skips_the_gap() {
        let s = slots(vec![(1, 0.5)]);
        let at = |x| s.slot_at(Pos2::new(x, 10.0));
        assert_eq!((at(-5.0), at(50.0), at(120.0), at(160.0), at(260.0), at(900.0)), (0, 0, 1, 1, 2, 2));
        assert_eq!(slots(Vec::new()).slot_at(Pos2::new(150.0, 0.0)), 1);
    }
}
