//! The glass highlight on what is picked: where it is as it glides from one pick to the next.

use egui::{Context, Rect};

use crate::app::workspace::panes::note_move::pick::Pick;
use crate::ui::motion::glide::{Lerp, animations};

/// How long the highlight takes from one pick to the next, in seconds.
const GLIDE: f64 = 0.3;

/// The highlight. It follows its pick as the list scrolls, and glides when the pick changes.
#[derive(Default)]
pub(super) struct Lens {
    on: Option<Pick>,
    /// Where it set off from, while it glides.
    from: Option<Rect>,
    start: f64,
    /// Where it was drawn last.
    at: Option<Rect>,
    /// Where it is going, or rests.
    to: Option<Rect>,
}

impl Lens {
    /// Where to draw the highlight this frame, its pick being drawn at `to`; `None` with nothing
    /// picked. The first pick has it at once, as there is nowhere to come from.
    pub(super) fn place(&mut self, ctx: &Context, pick: Option<&Pick>, to: Rect) -> Option<Rect> {
        let now = ctx.input(|i| i.time);
        if self.on.as_ref() != pick {
            self.from = self.at.filter(|_| animations(ctx));
            self.start = now;
            self.on = pick.cloned();
        }
        self.to = pick.map(|_| to);
        let t = ((now - self.start) / GLIDE) as f32;
        self.at = match (self.from, self.to) {
            (Some(from), Some(to)) if t < 1.0 => {
                ctx.request_repaint();
                Some(Rect::lerp(from, to, overshoot(t)))
            }
            _ => {
                self.from = None;
                self.to
            }
        };
        self.at
    }

    /// Where the highlight is going, or rests.
    #[cfg(test)]
    pub(super) fn target(&self) -> Option<Rect> {
        self.to
    }

    /// Whether it is between two picks.
    pub(super) fn gliding(&self) -> bool {
        self.from.is_some()
    }
}

/// From 0 to 1, going a little past 1 before it settles.
fn overshoot(t: f32) -> f32 {
    const PAST: f32 = 0.8;
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + (PAST + 1.0) * u * u * u + PAST * u * u
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, RawInput, Vec2};

    use super::*;

    fn row(n: usize) -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 40.0 * n as f32), Vec2::new(200.0, 40.0))
    }

    fn at(ctx: &Context, lens: &mut Lens, time: f64, pick: Option<&Pick>, to: Rect) -> Option<Rect> {
        let mut placed = None;
        let _ = ctx.run(RawInput { time: Some(time), ..Default::default() }, |ctx| placed = lens.place(ctx, pick, to));
        placed
    }

    #[test]
    fn it_glides_a_little_past_the_next_pick_and_lands_on_it() {
        let (ctx, mut lens) = (Context::default(), Lens::default());
        let (a, b) = (Pick::Folder("a".into()), Pick::Field);
        assert_eq!(at(&ctx, &mut lens, 0.0, None, Rect::NOTHING), None);
        assert_eq!(at(&ctx, &mut lens, 1.0, Some(&a), row(0)), Some(row(0)), "the first pick at once");
        assert_eq!(at(&ctx, &mut lens, 2.0, Some(&b), row(4)).unwrap().top().round(), 0.0, "it sets off");
        assert!(lens.gliding() && lens.target() == Some(row(4)));
        let tops: Vec<f32> = (1..30).map(|i| at(&ctx, &mut lens, 2.0 + 0.01 * f64::from(i), Some(&b), row(4)).unwrap().top()).collect();
        assert!(tops[0] > 0.0 && tops[0] < 80.0, "{tops:?}");
        let most = tops.iter().copied().fold(0.0, f32::max);
        assert!(most > 160.0 && most < 175.0, "{most}");
        assert_eq!(at(&ctx, &mut lens, 2.4, Some(&b), row(4)), Some(row(4)));
        assert!(!lens.gliding());
    }

    #[test]
    fn it_follows_its_row_as_the_list_scrolls_and_jumps_with_animations_off() {
        let (ctx, mut lens) = (Context::default(), Lens::default());
        let a = Pick::Folder("a".into());
        at(&ctx, &mut lens, 0.0, Some(&a), row(3));
        assert_eq!(at(&ctx, &mut lens, 1.0, Some(&a), row(2)), Some(row(2)), "scrolled");
        crate::ui::motion::glide::set_animations(&ctx, false);
        assert_eq!(at(&ctx, &mut lens, 2.0, Some(&Pick::Field), row(6)), Some(row(6)));
    }
}
