//! Momentum after a finger lifts: a quick swipe flings the content on, slowing down until it
//! stops. One set of numbers for every fling (lists, terminals, the title-bar tabs), so they
//! all feel the same.

use crate::ui::motion::glide;

/// A fling starts above this speed and stops below [`FLING_STOP`] (points a second).
pub const FLING_START: f32 = 300.0;
pub const FLING_STOP: f32 = 5.0;
/// How quickly a fling slows down: its speed falls by `e` every `1 / FLING_DECAY` seconds.
pub const FLING_DECAY: f32 = 4.0;

/// Scrolling on at a speed that decays. Keep it between frames and [`Fling::step`] it each one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fling {
    /// Points a second, signed as the caller's scroll direction.
    velocity: f32,
}

impl Fling {
    /// A fling at `velocity` points a second, when that's fast enough to fling and animations
    /// are on; asks for the frame that moves it.
    pub fn start(ctx: &egui::Context, velocity: f32) -> Option<Fling> {
        if !glide::animations(ctx) || velocity.abs() <= FLING_START {
            return None;
        }
        ctx.request_repaint();
        Some(Fling { velocity })
    }

    /// Move on by `dt` seconds: returns how far (in the velocity's direction), slowing down.
    /// Asks for another frame while it's still going; see [`Fling::done`].
    pub fn step(&mut self, ctx: &egui::Context, dt: f32) -> f32 {
        let d = self.velocity * dt;
        self.velocity *= (-dt * FLING_DECAY).exp();
        if !self.done() {
            ctx.request_repaint();
        }
        d
    }

    /// How fast it's going, in points a second.
    pub fn speed(&self) -> f32 {
        self.velocity.abs()
    }

    /// Whether it has slowed below [`FLING_STOP`] (drop it).
    pub fn done(&self) -> bool {
        self.velocity.abs() < FLING_STOP
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_quick_swipe_flings() {
        let ctx = egui::Context::default();
        assert!(Fling::start(&ctx, 200.0).is_none());
        assert!(Fling::start(&ctx, -FLING_START).is_none());
        assert!(Fling::start(&ctx, -800.0).is_some());
        glide::set_animations(&ctx, false);
        assert!(Fling::start(&ctx, 800.0).is_none(), "no flings without animations");
    }

    #[test]
    fn slows_down_and_stops() {
        let ctx = egui::Context::default();
        let mut f = Fling::start(&ctx, 1000.0).unwrap();
        let (mut total, mut last) = (0.0, f32::MAX);
        let mut frames = 0;
        while !f.done() {
            let d = f.step(&ctx, 0.016);
            assert!(d > 0.0 && d < last, "each step is shorter: {d} after {last}");
            (total, last) = (total + d, d);
            frames += 1;
            assert!(frames < 1000, "never stopped");
        }
        // The distance tends to velocity / decay.
        assert!((total - 1000.0 / FLING_DECAY).abs() < 10.0, "went {total}");
    }
}
