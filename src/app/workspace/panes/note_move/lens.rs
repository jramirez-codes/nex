//! The glass highlight on what is picked: where it is as it glides from one pick to the next.

use egui::{Context, Rect, Vec2};

use crate::app::workspace::panes::note_move::pick::Pick;
use crate::ui::motion::glide::{Lerp, animations};

/// How long the highlight takes from one pick to the next, in seconds.
const GLIDE: f64 = 0.3;

/// How far past the field's outline a glide may take the highlight.
const PAST_FIELD: f32 = 8.0;

/// Where a highlight can be this frame.
#[derive(Clone, Copy)]
pub(super) struct Room {
    /// The whole dialog.
    pub(super) dialog: Rect,
    /// The part of the list that is seen.
    pub(super) list: Rect,
    pub(super) field: Rect,
}

impl Room {
    /// What the highlight stays in on its way, `on_rows` from a row to a row.
    fn way(&self, on_rows: bool) -> Rect {
        if on_rows { self.list } else { self.list.union(self.field.expand2(Vec2::new(0.0, PAST_FIELD))) }
    }
}

/// The highlight. It follows its pick as the list scrolls, and glides when the pick changes.
/// Its places are kept from the dialog's top left, as the dialog moves when a phone's keyboard
/// comes or goes.
#[derive(Default)]
pub(super) struct Lens {
    on: Option<Pick>,
    /// Where it set off from, while it glides, and whether that was a row.
    from: Option<(Rect, bool)>,
    start: f64,
    /// Where it was drawn last.
    at: Option<Rect>,
    /// Where it is going, or rests.
    #[cfg(all(test, target_os = "linux"))]
    to: Option<Rect>,
    /// What it is cut to.
    #[cfg(all(test, target_os = "linux"))]
    clip: Option<Rect>,
    /// The dialog's top left.
    origin: Vec2,
}

impl Lens {
    /// Where to draw the highlight this frame, and what to cut it to, its pick being drawn at
    /// `to`; `None` with nothing picked. The first pick has it at once, as there is nowhere to
    /// come from. A row that is scrolled out of the list is glided to, and from, the list's edge.
    pub(super) fn place(&mut self, ctx: &Context, pick: Option<&Pick>, to: Rect, room: Room) -> Option<(Rect, Rect)> {
        let now = ctx.input(|i| i.time);
        self.origin = room.dialog.min.to_vec2();
        let on_row = |pick: Option<&Pick>| matches!(pick, Some(Pick::Folder(_)));
        if self.on.as_ref() != pick {
            // Set off mid glide, from between the rows and the field, it isn't on a row.
            let row = on_row(self.on.as_ref()) && self.from.is_none_or(|(_, row)| row);
            self.from = self.at.filter(|_| animations(ctx)).map(|at| (at, row));
            self.start = now;
            self.on = pick.cloned();
        }
        let t = ((now - self.start) / GLIDE) as f32;
        let (at, clip) = match self.from {
            Some((from, row)) if t < 1.0 && pick.is_some() => {
                ctx.request_repaint();
                let way = room.way(row && on_row(pick));
                let from = from.translate(self.origin);
                let from = if row { within(from, room.list) } else { from };
                let to = if on_row(pick) { within(to, room.list) } else { to };
                (within(Rect::lerp(from, to, overshoot(t)), way), way)
            }
            _ => {
                self.from = None;
                (to, if on_row(pick) { room.list } else { room.dialog })
            }
        };
        self.at = pick.map(|_| at.translate(-self.origin));
        #[cfg(all(test, target_os = "linux"))]
        {
            self.to = pick.map(|_| to.translate(-self.origin));
            self.clip = Some(clip);
        }
        pick.map(|_| (at, clip))
    }

    /// Where the highlight is going, or rests.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn target(&self) -> Option<Rect> {
        Some(self.to?.translate(self.origin))
    }

    /// The highlight as it was drawn last, cut to its clip.
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn seen(&self) -> Option<Rect> {
        Some(self.at?.translate(self.origin).intersect(self.clip?))
    }
}

/// `r` moved up or down as little as brings it inside `room`.
fn within(r: Rect, room: Rect) -> Rect {
    let top = r.top().min(room.bottom() - r.height()).max(room.top());
    r.translate(Vec2::new(0.0, top - r.top()))
}

/// From 0 to 1, going a little past 1 before it settles.
fn overshoot(t: f32) -> f32 {
    const PAST: f32 = 0.8;
    let u = t.clamp(0.0, 1.0) - 1.0;
    1.0 + (PAST + 1.0) * u * u * u + PAST * u * u
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, RawInput};

    use super::*;

    fn row(n: i32) -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 40.0 * n as f32), Vec2::new(200.0, 40.0))
    }

    /// A dialog of seven rows' room, the field in the place of an eighth.
    fn room() -> Room {
        Room { dialog: row(0).union(row(9)), list: row(0).union(row(6)), field: row(8) }
    }

    fn place(ctx: &Context, lens: &mut Lens, time: f64, pick: Option<&Pick>, to: Rect, room: Room) -> Option<Rect> {
        let mut placed = None;
        let _ = ctx.run(RawInput { time: Some(time), ..Default::default() }, |ctx| placed = lens.place(ctx, pick, to, room));
        placed.map(|(at, _)| at)
    }

    fn a_and_b() -> (Pick, Pick) {
        (Pick::Folder("a".into()), Pick::Folder("b".into()))
    }

    #[test]
    fn it_glides_a_little_past_the_next_pick_and_lands_on_it() {
        let (ctx, mut lens, (a, b)) = (Context::default(), Lens::default(), a_and_b());
        let mut at = |time, pick, to| place(&ctx, &mut lens, time, pick, to, room());
        assert_eq!(at(0.0, None, Rect::NOTHING), None);
        assert_eq!(at(1.0, Some(&a), row(0)), Some(row(0)), "the first pick at once");
        assert_eq!(at(2.0, Some(&b), row(4)).unwrap().top().round(), 0.0, "it sets off");
        let tops: Vec<f32> = (1..30).map(|i| at(2.0 + 0.01 * f64::from(i), Some(&b), row(4)).unwrap().top()).collect();
        assert!(tops[0] > 0.0 && tops[0] < 80.0, "{tops:?}");
        let most = tops.iter().copied().fold(0.0, f32::max);
        assert!(most > 160.0 && most < 175.0, "{most}");
        assert_eq!(at(2.4, Some(&b), row(4)), Some(row(4)));
    }

    #[test]
    fn it_follows_its_row_as_the_list_scrolls_and_jumps_with_animations_off() {
        let (ctx, mut lens, (a, _)) = (Context::default(), Lens::default(), a_and_b());
        place(&ctx, &mut lens, 0.0, Some(&a), row(3), room());
        assert_eq!(place(&ctx, &mut lens, 1.0, Some(&a), row(2), room()), Some(row(2)), "scrolled");
        crate::ui::motion::glide::set_animations(&ctx, false);
        assert_eq!(place(&ctx, &mut lens, 2.0, Some(&Pick::Field), row(8), room()), Some(row(8)));
    }

    #[test]
    fn a_glide_from_or_to_a_row_scrolled_away_stays_in_the_list() {
        let (a, b) = a_and_b();
        for (from, pick, to) in [(row(-20), &b, row(3)), (row(2), &b, row(30)), (row(-20), &b, row(30))] {
            let (ctx, mut lens) = (Context::default(), Lens::default());
            place(&ctx, &mut lens, 0.0, Some(&a), from, room());
            for i in 0..30 {
                let at = place(&ctx, &mut lens, 1.0 + 0.01 * f64::from(i), Some(pick), to, room()).unwrap();
                assert!(room().list.contains_rect(at), "{i}: {at:?}");
            }
        }
        // From the field up to a row far below the list: between the two, and never under the field.
        let (ctx, mut lens) = (Context::default(), Lens::default());
        place(&ctx, &mut lens, 0.0, Some(&Pick::Field), row(8), room());
        for i in 0..30 {
            let at = place(&ctx, &mut lens, 1.0 + 0.01 * f64::from(i), Some(&a), row(30), room()).unwrap();
            assert!(at.top() >= room().list.top() && at.bottom() <= room().field.bottom() + PAST_FIELD, "{i}: {at:?}");
        }
    }

    #[test]
    fn a_glide_goes_along_when_the_dialog_moves() {
        let (ctx, mut lens, (a, _)) = (Context::default(), Lens::default(), a_and_b());
        place(&ctx, &mut lens, 0.0, Some(&Pick::Field), row(8), room());
        // The keyboard goes as the row is tapped: everything is 100 further down.
        let by = Vec2::new(0.0, 100.0);
        let Room { dialog, list, field } = room();
        let moved = Room { dialog: dialog.translate(by), list: list.translate(by), field: field.translate(by) };
        let at = place(&ctx, &mut lens, 1.0, Some(&a), row(2).translate(by), moved).unwrap();
        assert!((at.top() - row(8).translate(by).top()).abs() < 1.0, "it sets off from the field: {at:?}");
    }
}
