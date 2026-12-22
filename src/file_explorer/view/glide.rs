//! The selection's glass between frames: one piece of glass on the selected item, gliding to
//! the next one as the selection moves (from row to row, or tile to tile). It is kept by the
//! item's path, in the listing's own coordinates (unscrolled), so it scrolls with its item.

use std::path::{Path, PathBuf};

use egui::Rect;

use crate::ui::motion::glide::{Lerp, ease_out};

/// How long a glide from one item to another takes, in seconds. It is eased out (fast at
/// first), so the glass keeps up when a held arrow key starts a new glide every few frames.
const GLIDE: f64 = 0.25;
/// How long the glass takes to fade in or out, in seconds.
const FADE: f64 = 0.18;

/// What is selected this frame, for the gliding glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::file_explorer) enum Selected<'a> {
    /// Nothing to mark: the glass fades out where it was.
    Nothing,
    /// One item, and where it is in the listing (unscrolled): the glass is on it.
    One(&'a Path, Rect),
    /// Several items, each with a still glass of its own: the gliding one goes at once.
    Many,
}

/// What was selected last time.
#[derive(Default)]
enum Last {
    /// Nothing is remembered (the first time, another folder, or several were selected): the
    /// next item gets its glass at once.
    #[default]
    Fresh,
    /// Nothing was selected: the next item's glass fades in.
    Nothing,
    One(PathBuf),
}

/// The glass while it shows.
#[derive(Clone, Copy)]
struct Glass {
    /// Where it was when it set off, and when; minus infinity when it isn't gliding.
    from: Rect,
    glide_start: f64,
    /// Where it is going, or rests.
    to: Rect,
    /// How strong it was when it began to fade in or out, and when; minus infinity when it
    /// isn't fading.
    from_strength: f32,
    fade_start: f64,
}

impl Glass {
    /// Simply there on `r`, at full strength.
    fn at(r: Rect) -> Self {
        Self { from: r, glide_start: f64::NEG_INFINITY, to: r, from_strength: 1.0, fade_start: f64::NEG_INFINITY }
    }

    /// Where it is at `now`.
    fn place(&self, now: f64) -> Rect {
        let t = progress(now, self.glide_start, GLIDE);
        if t < 1.0 { Rect::lerp(self.from, self.to, ease_out(t)) } else { self.to }
    }
}

/// How far along something that began at `start` and takes `duration` is, 0 to 1.
fn progress(now: f64, start: f64, duration: f64) -> f32 {
    ((now - start) / duration).clamp(0.0, 1.0) as f32
}

/// The gliding glass's state.
#[derive(Default)]
pub(in crate::file_explorer) struct SelectionGlass {
    folder: PathBuf,
    last: Last,
    glass: Option<Glass>,
}

impl SelectionGlass {
    /// Catch up with what's selected in `folder` at `now`. Returns where the glass is (in the
    /// listing, unscrolled) and how strong (0 to 1), if it shows.
    pub(in crate::file_explorer) fn update(&mut self, folder: &Path, selected: Selected, now: f64, animate: bool) -> Option<(Rect, f32)> {
        if self.folder != folder {
            *self = Self { folder: folder.to_owned(), ..Self::default() };
        }
        match selected {
            Selected::Many => {
                self.last = Last::Fresh;
                self.glass = None;
                None
            }
            Selected::One(path, r) => {
                let strength = self.strength(now);
                let mut g = self.glass.unwrap_or_else(|| Glass::at(r));
                match &self.last {
                    Last::One(last) if last == path => {}
                    Last::One(_) => {
                        // From where it has got to by now, not where the last frame drew it:
                        // with a move in every frame it would never leave.
                        (g.from, g.glide_start) = (g.place(now), now);
                        self.last = Last::One(path.to_owned());
                    }
                    Last::Nothing => {
                        g = Glass { from_strength: strength, fade_start: now, ..Glass::at(r) };
                        self.last = Last::One(path.to_owned());
                    }
                    Last::Fresh => {
                        g = Glass::at(r);
                        self.last = Last::One(path.to_owned());
                    }
                }
                if !animate {
                    (g.glide_start, g.fade_start) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
                }
                g.to = r;
                self.glass = Some(g);
                Some((g.place(now), self.strength(now)))
            }
            Selected::Nothing => {
                if matches!(self.last, Last::One(_)) {
                    let strength = self.strength(now);
                    if let Some(g) = &mut self.glass {
                        // It fades out where it is.
                        *g = Glass { from_strength: strength, fade_start: now, ..Glass::at(g.place(now)) };
                    }
                }
                self.last = Last::Nothing;
                if let Some(g) = &mut self.glass
                    && !animate
                {
                    g.fade_start = f64::NEG_INFINITY;
                }
                let strength = self.strength(now);
                if strength <= 0.0 {
                    self.glass = None;
                }
                self.glass.map(|g| (g.to, strength))
            }
        }
    }

    /// Whether it is still gliding or fading at `now` (so another frame must be drawn).
    pub(in crate::file_explorer) fn moving(&self, now: f64) -> bool {
        self.glass.is_some_and(|g| now - g.glide_start < GLIDE || now - g.fade_start < FADE)
    }

    /// How much the glass at `now` still leaves the selected item unmarked: 1 while it hasn't
    /// reached it (or has just begun to fade in on it), 0 once it covers it at full strength, or
    /// with nothing selected.
    pub(in crate::file_explorer) fn missing(&self, now: f64) -> f32 {
        let (Some(g), Last::One(_)) = (&self.glass, &self.last) else { return 0.0 };
        let over = g.place(now).intersect(g.to);
        let covered = if over.is_positive() { over.area() / g.to.area() } else { 0.0 };
        (1.0 - covered).max(1.0 - self.strength(now))
    }

    /// How strong the glass is at `now`: on its way to full on an item, else to nothing.
    fn strength(&self, now: f64) -> f32 {
        let to = if matches!(self.last, Last::One(_)) { 1.0 } else { 0.0 };
        self.glass.map_or(0.0, |g| f32::lerp(g.from_strength, to, progress(now, g.fade_start, FADE)))
    }
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Vec2};

    use super::*;

    fn row(i: usize) -> Rect {
        Rect::from_min_size(Pos2::new(0.0, 24.0 * i as f32), Vec2::new(200.0, 22.0))
    }

    fn folder() -> &'static Path {
        Path::new("folder")
    }

    fn one(g: &mut SelectionGlass, name: &str, i: usize, now: f64) -> (Rect, f32) {
        g.update(folder(), Selected::One(Path::new(name), row(i)), now, true).expect("glass on the selected item")
    }

    fn nothing(g: &mut SelectionGlass, now: f64) -> Option<(Rect, f32)> {
        g.update(folder(), Selected::Nothing, now, true)
    }

    /// Glass resting on row 0 (item "a").
    fn resting() -> SelectionGlass {
        let mut g = SelectionGlass::default();
        one(&mut g, "a", 0, 0.0);
        g
    }

    #[test]
    fn the_first_selection_is_there_at_once() {
        let mut g = SelectionGlass::default();
        assert_eq!(one(&mut g, "a", 2, 1.0), (row(2), 1.0));
        assert!(!g.moving(1.0));
    }

    #[test]
    fn a_move_glides_and_lands_exactly() {
        let mut g = resting();
        assert_eq!(one(&mut g, "b", 4, 1.0).0, row(0));
        let (mid, strength) = one(&mut g, "b", 4, 1.0 + GLIDE / 2.0);
        // Eased out: most of the way there by half time.
        assert!(mid.top() > row(3).top() && mid.top() < row(4).top(), "{mid:?}");
        assert_eq!(strength, 1.0);
        assert!(g.moving(1.0 + GLIDE / 2.0));
        assert_eq!(one(&mut g, "b", 4, 1.0 + GLIDE + 0.001).0, row(4));
        assert_eq!(g.missing(1.0 + GLIDE + 0.001), 0.0);
    }

    #[test]
    fn the_glass_keeps_up_with_a_held_arrow_key() {
        let mut g = resting();
        for i in 1..=60 {
            let now = 1.0 + 0.033 * i as f64;
            let r = one(&mut g, &format!("item {i}"), i, now).0;
            let behind = (row(i).top() - r.top()) / 24.0;
            assert!((0.0..=6.0).contains(&behind), "{behind} rows behind after {i} moves");
            // A key repeat leaves the item marked by its tint, not by the glass.
            assert!(g.missing(now) > 0.99);
            assert!(g.missing(now + 0.032) > 0.5);
        }
    }

    /// The selected item was deleted and the next one took its place, or it was renamed.
    #[test]
    fn another_item_in_the_same_place_is_never_unmarked() {
        let mut g = resting();
        for k in 0..12 {
            let now = 1.0 + 0.025 * k as f64;
            assert_eq!(one(&mut g, "b", 0, now), (row(0), 1.0));
            assert_eq!(g.missing(now), 0.0, "at {now}");
        }
    }

    #[test]
    fn a_far_item_is_unmarked_until_the_glass_reaches_it() {
        for far in [20, 500] {
            let mut g = resting();
            let mut on_the_way = 0;
            for k in 0..=250 {
                let now = 1.0 + 0.001 * k as f64;
                let r = one(&mut g, "b", far, now).0;
                if !r.intersects(row(far)) {
                    on_the_way += 1;
                    assert_eq!(g.missing(now), 1.0, "at {now}, the glass at {r:?}");
                }
            }
            assert!(on_the_way > 100, "{on_the_way}");
            assert_eq!(g.missing(1.0 + GLIDE + 0.001), 0.0);
        }
    }

    #[test]
    fn a_second_move_starts_where_the_glass_is() {
        let mut g = resting();
        let mut last = row(0);
        for k in 0..=50 {
            let now = 1.0 + 0.01 * f64::from(k);
            let (name, i) = if k < 12 { ("b", 4) } else { ("c", 1) };
            let r = one(&mut g, name, i, now).0;
            assert!((r.top() - last.top()).abs() < 12.0, "jumped at {k}: {last:?} to {r:?}");
            last = r;
        }
        assert_eq!(last, row(1));
    }

    #[test]
    fn a_new_rect_for_the_same_item_is_followed_at_once() {
        let mut g = resting();
        assert_eq!(one(&mut g, "a", 5, 1.0), (row(5), 1.0));
        assert!(!g.moving(1.0));
    }

    #[test]
    fn nothing_fades_it_out_where_it_was() {
        let mut g = resting();
        assert_eq!(nothing(&mut g, 1.0), Some((row(0), 1.0)));
        let (r, strength) = nothing(&mut g, 1.0 + FADE / 2.0).unwrap();
        assert_eq!(r, row(0));
        assert!((strength - 0.5).abs() < 0.01, "{strength}");
        assert!(g.moving(1.0 + FADE / 2.0));
        assert_eq!(nothing(&mut g, 1.0 + FADE + 0.001), None);
        assert!(!g.moving(1.0 + FADE + 0.001));
    }

    #[test]
    fn a_selection_after_nothing_fades_in_on_its_item() {
        let mut g = resting();
        nothing(&mut g, 1.0);
        let (_, left) = nothing(&mut g, 1.0 + FADE / 2.0).unwrap();
        let (r, strength) = one(&mut g, "b", 3, 1.0 + FADE / 2.0);
        assert_eq!(r, row(3));
        assert!((strength - left).abs() < 0.001, "{strength} from {left}");
        assert!(g.moving(1.0 + FADE / 2.0));
        assert_eq!(one(&mut g, "b", 3, 1.0 + FADE * 2.0), (row(3), 1.0));
        assert!(!g.moving(1.0 + FADE * 2.0));
    }

    #[test]
    fn many_drops_it_and_the_next_one_is_at_full_strength() {
        let mut g = resting();
        assert_eq!(g.update(folder(), Selected::Many, 1.0, true), None);
        assert!(!g.moving(1.0));
        assert_eq!(one(&mut g, "b", 3, 1.05), (row(3), 1.0));
    }

    #[test]
    fn another_folder_does_not_glide_or_fade() {
        let mut g = resting();
        let other = Path::new("other");
        assert_eq!(g.update(other, Selected::One(Path::new("b"), row(3)), 1.0, true), Some((row(3), 1.0)));
        assert!(!g.moving(1.0));
        assert_eq!(nothing(&mut g, 2.0), None);
    }

    #[test]
    fn without_animations_every_change_is_immediate() {
        let mut g = resting();
        let b = Selected::One(Path::new("b"), row(3));
        assert_eq!(g.update(folder(), b, 1.0, false), Some((row(3), 1.0)));
        assert_eq!(g.update(folder(), Selected::Nothing, 1.0, false), None);
        assert_eq!(g.update(folder(), b, 1.0, false), Some((row(3), 1.0)));
        assert!(!g.moving(1.0));
    }
}
