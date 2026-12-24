//! The outline view's tree connectors: the lines from a parent row down to its children, drawn on
//! the device's pixel grid so stacked rows' pieces join into one line. [`icon_branch_part`] draws
//! one row's piece, [`branch_geometry`] works out where it goes.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke};

/// A tree connector from a parent down to the row in `r` (an outline view's `└` when
/// `last`, else its `├`): a line down `r`'s left edge from the top, turning with a rounded
/// elbow into an arm out to `r`'s right edge at its middle; when not `last` the line also
/// carries on to the bottom, to the next row. `r` spans the row's height, so stacked rows'
/// connectors join into one line. Drawn on the device's pixel grid ([`branch_geometry`]).
///
/// Its line is drawn only from `top` to `bottom` (a moving connector's piece, fitted to the
/// pieces above and below it, see `agents::view::paint::connectors`): the elbow and arm stay where
/// `r` puts them, and an L's line still stops where its curve starts. At rest `top` and
/// `bottom` are `r`'s.
pub fn icon_branch_part(p: &Painter, r: Rect, c: Color32, last: bool, top: f32, bottom: f32) {
    let ppp = p.pixels_per_point();
    let b = branch_geometry(r, last, ppp);
    let stem = branch_part_stem(&b, r, last, top, bottom, ppp);
    if stem.height() > 0.0 {
        p.rect_filled(stem, 0, c);
    }
    let clip = p.clip_rect().intersect(b.elbow_clip);
    p.with_clip_rect(clip).add(Shape::line(b.elbow, Stroke::new(b.width, c)));
}

/// [`icon_branch_part`]'s line, for `b` (`r`'s geometry): from `top` to `bottom`, or for an
/// L from `top` to where its curve starts. Empty (no height) when there's none to draw.
pub fn branch_part_stem(b: &BranchGeometry, r: Rect, last: bool, top: f32, bottom: f32, ppp: f32) -> Rect {
    if last {
        Rect::from_min_max(Pos2::new(b.stem.left(), snap(top, ppp).min(b.stem.bottom())), b.stem.max)
    } else {
        branch_stem(r.left(), top, bottom, ppp)
    }
}

/// A connector's line running on down `x` from `top` to `bottom`, past rows it doesn't
/// branch to: the same column, on the same pixels, as [`icon_branch_part`]'s at that `x`.
pub fn icon_branch_run(p: &Painter, x: f32, top: f32, bottom: f32, c: Color32) {
    p.rect_filled(branch_stem(x, top, bottom, p.pixels_per_point()), 0, c);
}

/// How thick a connector's line is: about 1.2 points, in whole device pixels.
pub fn branch_width(ppp: f32) -> f32 {
    (1.2 * ppp).round().max(1.0) / ppp
}

/// A connector's vertical line at `x` from `top` to `bottom`, as a rect whose every edge
/// is on a pixel boundary: the same `x` always lands on the same pixel column, and a row's
/// bottom and the next one's top (the same number) on the same boundary, so stacked pieces
/// meet with no gap, overlap or sideways step.
pub fn branch_stem(x: f32, top: f32, bottom: f32, ppp: f32) -> Rect {
    let w = branch_width(ppp);
    let left = snap(x - w / 2.0, ppp);
    Rect::from_min_max(Pos2::new(left, snap(top, ppp)), Pos2::new(left + w, snap(bottom, ppp)))
}

/// `v` on the nearest pixel boundary.
fn snap(v: f32, ppp: f32) -> f32 {
    (v * ppp).round() / ppp
}

/// [`icon_branch_part`]'s shapes, on the pixel grid at `ppp` pixels per point.
#[derive(Debug, Clone, PartialEq)]
pub struct BranchGeometry {
    /// The vertical line: down to where the elbow starts, or (a tee) on to the bottom.
    pub stem: Rect,
    /// The elbow and the arm out to the right, a stroke `width` thick.
    pub elbow: Vec<Pos2>,
    /// Where the elbow is drawn: off the stem's pixels, so the two never paint a pixel
    /// twice (the line is translucent, and a doubled pixel shows as a bright spot).
    pub elbow_clip: Rect,
    pub width: f32,
}

/// Works out [`icon_branch_part`] for `r`. The line's edges sit on pixel boundaries (its
/// centre snapped by its whole-pixel width, as [`branch_stem`]), the arm's too, and the
/// elbow's radius is whole pixels, so the curve leaves the line and meets the arm exactly.
/// (egui rounds a lone axis-aligned segment to pixels, but not a polyline, so the two
/// halves of a tee drawn that way stepped sideways by up to half a pixel.)
pub fn branch_geometry(r: Rect, last: bool, ppp: f32) -> BranchGeometry {
    let w = branch_width(ppp);
    let line = branch_stem(r.left(), r.top(), r.bottom(), ppp);
    let x = line.center().x;
    // The arm's centre: its edges on boundaries, as the line's are.
    let y = snap(r.center().y - w / 2.0, ppp) + w / 2.0;
    let rad = snap(5.0_f32.min(r.width()).min(r.height() / 2.0), ppp).max(1.0 / ppp);
    const N: usize = 6;
    // A quarter circle centred `rad` right of the line and `rad` above the arm.
    let arc = (0..=N).map(|i| {
        let a = std::f32::consts::FRAC_PI_2 * i as f32 / N as f32;
        Pos2::new(x + rad * (1.0 - a.cos()), y - rad * (1.0 - a.sin()))
    });
    let wide = r.expand(w);
    if last {
        // The line stops on the boundary at (or just above) where the curve starts, and the
        // curve picks up from there, cut off above it.
        let end = snap(y - rad - w / 2.0, ppp) + ((w * ppp).round() / 2.0).floor() / ppp;
        let stem = Rect::from_min_max(line.min, Pos2::new(line.right(), end.max(line.top())));
        let mut elbow = vec![Pos2::new(x, stem.bottom())];
        elbow.extend(arc.skip_while(|p| p.y <= stem.bottom() + 1e-3));
        elbow.push(Pos2::new(r.right(), y));
        BranchGeometry { stem, elbow, elbow_clip: Rect::from_min_max(Pos2::new(wide.left(), stem.bottom()), wide.max), width: w }
    } else {
        // The line runs the whole height; the curve is cut off where it overlaps it.
        let mut elbow: Vec<Pos2> = arc.collect();
        elbow.push(Pos2::new(r.right(), y));
        BranchGeometry { stem: line, elbow, elbow_clip: Rect::from_min_max(Pos2::new(line.right(), wide.top()), wide.max), width: w }
    }
}

/// The way along a connector from its parent down to the row in `slot`: from `top` on the line,
/// round the elbow, to the arm's end; exactly on what [`icon_branch_part`] draws. Empty when the
/// arm isn't below `top` (nothing of the line is drawn then).
pub fn branch_path(slot: Rect, top: f32, ppp: f32) -> Vec<Pos2> {
    // An L's points: from where the line stops, round the curve and out; a tee's are on it too.
    let b = branch_geometry(slot, true, ppp);
    if b.elbow.last().is_none_or(|end| end.y <= top) {
        return Vec::new();
    }
    let mut path = vec![Pos2::new(b.stem.center().x, top)];
    path.extend(b.elbow.into_iter().filter(|p| p.y >= top));
    path.dedup();
    path
}

/// The way between two rows on one line, from the arm's end of the one in `upper` to that of the
/// one in `lower`: back along the upper arm, round onto the line (its elbow's curve turned
/// downward, so the way turns smoothly rather than doubling back), down the line and round the
/// lower elbow. Empty when the lower elbow doesn't start below that turn (rows passing each other).
pub fn branch_path_between(upper: Rect, lower: Rect, ppp: f32) -> Vec<Pos2> {
    // A tee's points are its whole curve and arm; mirrored in the arm's height they turn down.
    let elbow = branch_geometry(upper, false, ppp).elbow;
    let Some(arm) = elbow.last().map(|end| end.y) else { return Vec::new() };
    let mut path: Vec<Pos2> = elbow.iter().rev().map(|p| Pos2::new(p.x, 2.0 * arm - p.y)).collect();
    let Some(turned) = path.last().map(|end| end.y) else { return Vec::new() };
    if branch_geometry(lower, true, ppp).elbow.first().is_none_or(|start| start.y < turned) {
        return Vec::new();
    }
    path.extend(branch_path(lower, turned, ppp));
    path.dedup();
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A way down a connector starts at the height asked for on the line, ends at the arm's end
    /// and stays on the line and the elbow; there is none once the arm isn't below the start.
    #[test]
    fn a_way_down_a_connector_stays_on_it() {
        let on_segment = |p: Pos2, a: Pos2, b: Pos2| {
            let t = ((p - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t) < 1e-3
        };
        for ppp in [1.0, 1.25, 2.0] {
            for (x0, y0) in [(10.0, 0.0), (37.3, 12.7), (121.45, 3.333), (0.19, 0.61)] {
                let slot = Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x0 + 9.0, y0 + 46.0));
                let b = branch_geometry(slot, true, ppp);
                let x = b.stem.center().x;
                let end = *b.elbow.last().unwrap();
                // From above the row, from its top, from where the curve starts and from on it.
                for top in [y0 - 80.0, y0, b.stem.bottom(), b.stem.bottom() + 2.0] {
                    let path = branch_path(slot, top, ppp);
                    assert_eq!((path[0], *path.last().unwrap()), (Pos2::new(x, top), end), "ppp {ppp} from {top}");
                    assert!(path.windows(2).all(|w| w[0] != w[1] && w[1].y >= w[0].y), "no point twice: {path:?}");
                    // A start beside the curve is within a point of it.
                    for &p in &path[usize::from(top > b.stem.bottom())..] {
                        let on_stem = (p.x - x).abs() < 1e-3 && p.y >= top && p.y <= b.stem.bottom() + 1e-3;
                        assert!(on_stem || b.elbow.windows(2).any(|w| on_segment(p, w[0], w[1])), "ppp {ppp}: {p:?} off the line");
                    }
                }
                for top in [end.y, end.y + 1.0] {
                    assert!(branch_path(slot, top, ppp).is_empty(), "the arm isn't below {top}");
                }
            }
        }
    }

    /// A way between two rows goes from the upper arm's end to the lower's, only ever down,
    /// close to what is drawn and never doubling back; there is none while the rows pass.
    #[test]
    fn a_way_between_two_rows_stays_by_the_line() {
        // The turn is up to 0.38 of the elbow's radius off what is drawn (5 points, a little
        // more where it rounds up to whole pixels).
        const TURN: f32 = 2.05;
        let off = |p: Pos2, a: Pos2, b: Pos2| {
            let t = ((p - a).dot(b - a) / (b - a).length_sq().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a + (b - a) * t)
        };
        for ppp in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for (x0, y0) in [(10.0, 0.0), (37.3, 12.7), (121.45, 3.333), (0.19, 0.61)] {
                let slot = |y: f32| Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x0 + 9.0, y + 46.0));
                for apart in [20.0, 46.0, 138.4] {
                    let (upper, lower) = (slot(y0), slot(y0 + apart));
                    // The upper row's tee, the line on down to the lower row's L, and the L.
                    let (tee, l) = (branch_geometry(upper, false, ppp), branch_geometry(lower, true, ppp));
                    let x = l.stem.center().x;
                    let run = [Pos2::new(x, upper.top()), Pos2::new(x, l.stem.bottom())];
                    let drawn: Vec<[Pos2; 2]> =
                        [&tee.elbow[..], &l.elbow[..], &run[..]].iter().flat_map(|line| line.windows(2).map(|w| [w[0], w[1]])).collect();
                    let path = branch_path_between(upper, lower, ppp);
                    let what = format!("ppp {ppp} at {x0},{y0}, {apart} apart: {path:?}");
                    assert_eq!((path.first(), path.last()), (tee.elbow.last(), l.elbow.last()), "{what}");
                    assert!(path.windows(2).all(|w| w[0] != w[1] && w[1].y >= w[0].y - 1e-4), "{what}");
                    assert!(path.windows(3).all(|w| (w[1] - w[0]).dot(w[2] - w[1]) > 0.0), "doubles back: {what}");
                    for w in path.windows(2) {
                        for i in 0..=20 {
                            let p = w[0] + (w[1] - w[0]) * (i as f32 / 20.0);
                            assert!(drawn.iter().any(|d| off(p, d[0], d[1]) <= TURN), "{p:?} is off: {what}");
                        }
                    }
                }
                for apart in [0.0, 4.0, -46.0] {
                    assert!(branch_path_between(slot(y0), slot(y0 + apart), ppp).is_empty(), "ppp {ppp}: rows {apart} apart");
                }
            }
        }
    }

    /// The L leaves its line at the left edge and meets the right edge at the middle; a tee's
    /// line also runs on to the bottom.
    #[test]
    fn a_branch_is_an_l_and_a_tee_runs_on_down() {
        let r = Rect::from_min_max(Pos2::new(10.0, 0.0), Pos2::new(16.0, 46.0));
        let l = branch_geometry(r, true, 1.0);
        assert_eq!(l.stem, Rect::from_min_max(Pos2::new(10.0, 0.0), Pos2::new(11.0, 18.0)));
        assert_eq!((l.elbow[0], *l.elbow.last().unwrap()), (Pos2::new(10.5, 18.0), Pos2::new(16.0, 23.5)));
        assert!(l.elbow.windows(2).all(|w| w[1].x >= w[0].x && w[1].y >= w[0].y), "down, round, then out");
        let t = branch_geometry(r, false, 1.0);
        assert_eq!(t.stem, Rect::from_min_max(Pos2::new(10.0, 0.0), Pos2::new(11.0, 46.0)), "a tee runs on");
        assert_eq!(t.elbow_clip.left(), t.stem.right(), "its curve is cut off the line");
    }

    /// At any scale and any fractional place, a connector's edges are on pixel boundaries
    /// and its line whole pixels wide; stacked rows' lines (├ over ├ over └, with runs
    /// between) share one column and meet with no gap or overlap; the arm is at the row's
    /// middle to within half a pixel and the elbow lands on it exactly.
    #[test]
    fn connectors_sit_on_whole_pixels_and_stack_into_one_line() {
        let on_grid = |v: f32, ppp: f32| ((v * ppp) - (v * ppp).round()).abs() < 1e-3;
        for ppp in [1.0, 1.25, 1.5, 1.75, 2.0, 2.625, 2.75, 3.0, 3.5] {
            for (x0, y0) in [(10.0, 0.0), (37.3, 12.7), (121.45, 3.333), (0.19, 0.61)] {
                let rows = [(0.0, false), (1.0, false), (3.0, true)];
                let slot = |i: f32| Rect::from_min_max(Pos2::new(x0, y0 + i * 46.0), Pos2::new(x0 + 9.0, y0 + (i + 1.0) * 46.0));
                let b: Vec<BranchGeometry> = rows.iter().map(|&(i, last)| branch_geometry(slot(i), last, ppp)).collect();
                let run = branch_stem(x0, y0 + 2.0 * 46.0, y0 + 3.0 * 46.0, ppp);
                let w = b[0].width;
                assert!(on_grid(w, ppp) && w * ppp >= 1.0, "ppp {ppp}: width {w}");
                for g in &b {
                    let s = g.stem;
                    assert!([s.left(), s.right(), s.top(), s.bottom()].iter().all(|&v| on_grid(v, ppp)), "ppp {ppp} at {x0},{y0}: {s:?}");
                    assert!((s.width() - w).abs() < 1e-4);
                    assert_eq!((s.left(), s.right()), (b[0].stem.left(), b[0].stem.right()), "one column");
                    let arm = *g.elbow.last().unwrap();
                    assert!(on_grid(arm.y - w / 2.0, ppp) && on_grid(arm.y + w / 2.0, ppp), "arm edges on pixels: {arm:?}");
                    assert!((g.elbow[g.elbow.len() - 2].y - arm.y).abs() < 1e-4, "the curve ends on the arm");
                    assert!(g.elbow.windows(2).all(|w| w[1].x >= w[0].x - 1e-4 && w[1].y >= w[0].y - 1e-4));
                    assert!((g.elbow[0].x - s.center().x).abs() < 1e-4, "the curve leaves the line's centre");
                }
                assert_eq!((run.left(), run.right()), (b[0].stem.left(), b[0].stem.right()), "a run is the same column");
                // ├ meets ├, ├ meets the run, the run meets └: edge to edge.
                assert_eq!(b[0].stem.bottom(), b[1].stem.top());
                assert_eq!(b[1].stem.bottom(), run.top());
                assert_eq!(run.bottom(), b[2].stem.top());
                // └'s line stops where its curve starts, which is drawn from there on only.
                let l = &b[2];
                assert_eq!((l.elbow[0].y, l.elbow_clip.top()), (l.stem.bottom(), l.stem.bottom()));
                for (g, &(i, _)) in b.iter().zip(&rows) {
                    let mid = slot(i).center().y;
                    assert!((g.elbow.last().unwrap().y - mid).abs() <= 0.5 / ppp + 1e-4, "arm at the middle");
                }
            }
        }
    }
}
