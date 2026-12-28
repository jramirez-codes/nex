//! A scrolled view for panes that draw their own content (Agents, Changes, the explorer):
//! the wheel, a finger (following it, then flinging on), keeping a selection in view, easing
//! toward a keyboard jump, staying in range, and the overlay scrollbar.
//!
//! ```ignore
//! // Each frame, before drawing the content at `area.top() - self.scroll.pos`:
//! let reveal = std::mem::take(&mut self.reveal).then(|| sel_top - PAD..sel_bottom + PAD);
//! self.scroll.update(ui, area, content_h, reveal);
//! // …draw…
//! self.scroll.scrollbar(ui, painter, area, id, content_h);
//! ```

use std::ops::Range;

use egui::{Id, Painter, Rect, Ui};

use crate::ui::motion::glide;
use crate::ui::motion::touch_pan::TouchPan;
use crate::ui::widgets::{ScrollSpan, overlay_scrollbar};

/// One scrolled view's position. Keep it between frames.
#[derive(Clone, Copy, Debug)]
pub struct ScrollView {
    /// The offset drawn this frame: how far the content is scrolled up, in points.
    pub pos: f32,
    /// Where `pos` is easing to; the same as `pos` unless a key jumped (see [`ScrollView::ease_to`]).
    pub target: f32,
    /// Scrolling with a finger.
    pub pan: TouchPan,
    /// When it last scrolled (`ui.input(|i| i.time)`), so the scrollbar shows for a moment.
    pub active_at: f64,
}

impl Default for ScrollView {
    fn default() -> Self {
        ScrollView { pos: 0.0, target: 0.0, pan: TouchPan::default(), active_at: -10.0 }
    }
}

impl ScrollView {
    /// Jump straight to `offset` (a drag of the scrollbar, a new list, a selection brought
    /// into view). A fling under way stops: it would carry the view off again.
    pub fn set(&mut self, offset: f32) {
        self.pan.stop();
        self.pos = offset;
        self.target = offset;
    }

    /// What is in view moved `d` points down the content (lines came in above it): go with it,
    /// a fling or an eased jump going on.
    pub fn shift(&mut self, d: f32) {
        self.pos += d;
        self.target += d;
    }

    /// Scroll by `d` points from where it's heading, at once (the wheel, a finger, a fling:
    /// unlike a jump, this keeps a fling going).
    pub fn by(&mut self, d: f32) {
        self.target += d;
        self.pos = self.target;
    }

    /// Ease toward `offset` over the next frames (a key: a page down, the next hunk), stopping
    /// a fling. It is kept in range by [`ScrollView::update`], so `f32::MAX` means the end.
    pub fn ease_to(&mut self, offset: f32) {
        self.pan.stop();
        self.target = offset;
    }

    /// The largest offset for `content_h` points of content in a view `view_h` tall.
    pub fn max_offset(content_h: f32, view_h: f32) -> f32 {
        (content_h - view_h).max(0.0)
    }

    /// This frame's scrolling of `area`, showing `content_h` points of content: the wheel
    /// (not with Ctrl / Cmd held, which zooms) and a finger over `area`, then `reveal` (a span
    /// of content, such as the selected row with its margin) brought into view when it's
    /// given, then kept in range (a fling stops at the ends) and eased toward a key's jump.
    /// Call once a frame, before drawing at `pos`.
    pub fn update(&mut self, ui: &Ui, area: Rect, content_h: f32, reveal: Option<Range<f32>>) {
        let now = ui.input(|i| i.time);
        if ui.rect_contains_pointer(area) && !ui.input(|i| i.modifiers.command) {
            let d = ui.input(|i| i.smooth_scroll_delta.y);
            if d != 0.0 {
                self.by(-d);
                self.active_at = now;
            }
        }
        let d = self.pan.delta(ui, area);
        if d != 0.0 {
            self.by(d);
            self.active_at = now;
        }
        if let Some(span) = reveal {
            if span.start < self.target {
                self.set(span.start);
            } else if span.end > self.target + area.height() {
                self.set(span.end - area.height());
            }
        }
        let max = Self::max_offset(content_h, area.height());
        if self.target < 0.0 || self.target > max {
            self.pan.stop();
        }
        self.target = self.target.clamp(0.0, max);
        self.pos = self.pos.clamp(0.0, max);
        if self.step(ui.ctx()) {
            self.active_at = now;
        }
    }

    /// Move `pos` toward `target`; true while still moving.
    fn step(&mut self, ctx: &egui::Context) -> bool {
        if (self.target - self.pos).abs() < 0.5 || !glide::animations(ctx) {
            self.pos = self.target;
            return false;
        }
        let dt = ctx.input(|i| i.stable_dt).min(0.05);
        self.pos += (self.target - self.pos) * (dt * 16.0).min(1.0);
        ctx.request_repaint();
        true
    }

    /// The overlay scrollbar along `track`'s right edge (see [`overlay_scrollbar`]); dragging
    /// its thumb scrolls. `track` is normally the `area` given to [`ScrollView::update`].
    pub fn scrollbar(&mut self, ui: &Ui, painter: &Painter, track: Rect, id: Id, content_h: f32) {
        let span = ScrollSpan { offset: self.pos, content: content_h, view: track.height() };
        if let Some(to) = overlay_scrollbar(ui, painter, track, id, span, &mut self.active_at) {
            self.set(to);
        }
    }
}

#[cfg(test)]
mod tests {
    use egui::{Event, MouseWheelUnit, PointerButton, Pos2, RawInput, TouchDeviceId, TouchId, TouchPhase, Vec2};

    use super::*;

    const AREA: Rect = Rect { min: Pos2::new(0.0, 0.0), max: Pos2::new(400.0, 600.0) };
    const CONTENT: f32 = 2000.0;

    struct Sim {
        ctx: egui::Context,
        view: ScrollView,
        t: f64,
        /// What the next frame reveals.
        reveal: Option<Range<f32>>,
    }

    impl Sim {
        fn new() -> Self {
            Sim { ctx: egui::Context::default(), view: ScrollView::default(), t: 0.0, reveal: None }
        }
        fn frame(&mut self, events: Vec<Event>) {
            self.t += 0.016;
            let input = RawInput { events, time: Some(self.t), ..Default::default() };
            let (view, reveal) = (&mut self.view, self.reveal.take());
            let _ = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| view.update(ui, AREA, CONTENT, reveal.clone()));
            });
        }
        fn settle(&mut self) {
            for _ in 0..120 {
                self.frame(vec![]);
            }
        }
        fn wheel(&mut self, at: Pos2, dy: f32, modifiers: egui::Modifiers) {
            self.frame(vec![Event::PointerMoved(at), Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, dy), modifiers }]);
            self.settle();
        }
        fn touch(&mut self, phase: TouchPhase, pos: Pos2) {
            let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }];
            match phase {
                TouchPhase::Start => {
                    ev.push(Event::PointerMoved(pos));
                    ev.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
                }
                TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
                _ => {
                    ev.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
                    ev.push(Event::PointerGone);
                }
            }
            self.frame(ev);
        }
        fn swipe(&mut self, from: Pos2, to: Pos2, steps: usize) {
            self.touch(TouchPhase::Start, from);
            for k in 1..=steps {
                self.touch(TouchPhase::Move, from + (to - from) * (k as f32 / steps as f32));
            }
            self.touch(TouchPhase::End, to);
        }
    }

    #[test]
    fn the_wheel_scrolls_over_the_area_only() {
        let mut s = Sim::new();
        s.wheel(Pos2::new(200.0, 300.0), -120.0, Default::default());
        assert!((s.view.pos - 120.0).abs() < 1.0, "scrolled to {}", s.view.pos);
        assert_eq!(s.view.pos, s.view.target);
        let at = s.view.pos;
        s.wheel(Pos2::new(500.0, 300.0), -120.0, Default::default());
        assert_eq!(s.view.pos, at, "the wheel outside the area scrolled");
        s.wheel(Pos2::new(200.0, 300.0), -120.0, egui::Modifiers::COMMAND);
        assert_eq!(s.view.pos, at, "Ctrl+wheel (zoom) scrolled");
    }

    #[test]
    fn stays_in_range() {
        let mut s = Sim::new();
        s.wheel(Pos2::new(200.0, 300.0), 500.0, Default::default());
        assert_eq!(s.view.pos, 0.0);
        s.view.ease_to(f32::MAX);
        s.settle();
        assert_eq!((s.view.pos, s.view.target), (CONTENT - AREA.height(), CONTENT - AREA.height()));
        // Content shorter than the view doesn't scroll at all.
        let ctx = egui::Context::default();
        let mut v = ScrollView::default();
        v.set(50.0);
        let _ = ctx.run(RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| v.update(ui, AREA, 100.0, None));
        });
        assert_eq!(v.pos, 0.0);
    }

    #[test]
    fn a_key_jump_eases_there() {
        let mut s = Sim::new();
        s.view.ease_to(300.0);
        s.frame(vec![]);
        assert!(s.view.pos > 0.0 && s.view.pos < 300.0, "jumped at once to {}", s.view.pos);
        assert!(s.view.active_at > 0.0, "the scrollbar isn't shown while it moves");
        s.settle();
        assert_eq!(s.view.pos, 300.0);
    }

    #[test]
    fn a_settled_view_asks_for_no_frames() {
        let mut s = Sim::new();
        let delay = |s: &mut Sim| {
            s.t += 0.016;
            let input = RawInput { time: Some(s.t), ..Default::default() };
            let view = &mut s.view;
            let out = s.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| view.update(ui, AREA, CONTENT, None));
            });
            out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
        };
        s.view.ease_to(300.0);
        assert_eq!(delay(&mut s), std::time::Duration::ZERO, "moving");
        for _ in 0..200 {
            delay(&mut s);
        }
        assert_eq!(s.view.pos, s.view.target);
        assert_eq!(delay(&mut s), std::time::Duration::MAX);
    }

    #[test]
    fn without_animations_a_key_jump_is_instant() {
        let mut s = Sim::new();
        glide::set_animations(&s.ctx, false);
        s.view.ease_to(300.0);
        s.frame(vec![]);
        assert_eq!(s.view.pos, 300.0);
    }

    #[test]
    fn reveal_brings_a_span_into_view() {
        let mut s = Sim::new();
        // Below the view: scrolled until its end is at the bottom.
        s.reveal = Some(900.0..940.0);
        s.frame(vec![]);
        assert_eq!(s.view.pos, 340.0);
        // Already in view: nothing moves.
        s.reveal = Some(500.0..540.0);
        s.frame(vec![]);
        assert_eq!(s.view.pos, 340.0);
        // Above it: scrolled until its start is at the top.
        s.reveal = Some(100.0..140.0);
        s.frame(vec![]);
        assert_eq!(s.view.pos, 100.0);
        // Beyond the content: as far as it goes.
        s.reveal = Some(-30.0..10.0);
        s.frame(vec![]);
        assert_eq!(s.view.pos, 0.0);
    }

    #[test]
    fn a_finger_scrolls_and_flings_on() {
        let mut s = Sim::new();
        let p = Pos2::new(200.0, 400.0);
        s.swipe(p, p - Vec2::new(0.0, 200.0), 4);
        let lifted = s.view.pos;
        assert!(lifted > 100.0, "the finger moved it only {lifted}");
        assert!(s.view.active_at > 0.0);
        s.settle();
        assert!(s.view.pos > lifted + 20.0, "no fling: {lifted} -> {}", s.view.pos);
        assert_eq!(s.view.pos, s.view.target);
    }

    /// Fling the view down from the top: returns once the finger has lifted, the view still
    /// moving.
    fn fling(s: &mut Sim) {
        let p = Pos2::new(200.0, 500.0);
        s.swipe(p, p - Vec2::new(0.0, 300.0), 4);
        s.frame(vec![]);
        assert!(s.view.pan.flinging(&s.ctx), "no fling");
    }

    #[test]
    fn a_jump_stops_a_fling() {
        // A new list: back to the top, and it stays there.
        let mut s = Sim::new();
        fling(&mut s);
        s.view.set(0.0);
        s.settle();
        assert_eq!(s.view.pos, 0.0, "the fling carried on after the jump");
        // A key's jump: it ends where the key sent it.
        let mut s = Sim::new();
        fling(&mut s);
        s.view.ease_to(50.0);
        s.settle();
        assert_eq!(s.view.pos, 50.0, "the fling carried on after the key");
    }

    #[test]
    fn a_reveal_stops_a_fling() {
        let mut s = Sim::new();
        fling(&mut s);
        // The selection is above the view: brought back into view, and kept there.
        s.reveal = Some(10.0..50.0);
        s.frame(vec![]);
        s.settle();
        assert_eq!(s.view.pos, 10.0, "the fling carried the selection off screen");
    }

    #[test]
    fn the_wheel_and_a_finger_keep_a_fling_going() {
        let mut s = Sim::new();
        fling(&mut s);
        s.view.by(1.0);
        assert!(s.view.pan.flinging(&s.ctx));
    }

    #[test]
    fn a_fling_stops_at_the_top() {
        let mut s = Sim::new();
        s.view.set(30.0);
        let p = Pos2::new(200.0, 100.0);
        s.swipe(p, p + Vec2::new(0.0, 300.0), 4);
        s.settle();
        assert_eq!(s.view.pos, 0.0);
        // The fling was stopped, not left running against the edge: a reveal further down
        // stays where it put the view.
        s.reveal = Some(900.0..940.0);
        s.frame(vec![]);
        s.settle();
        assert_eq!(s.view.pos, 340.0);
    }
}
