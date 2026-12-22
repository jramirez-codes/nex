//! Small vector icons: the codicons in pane headers and window chrome, and the outline view's
//! tree connectors. App tiles live in [tile](crate::ui::icons::tile), process kinds in
//! [process](crate::ui::icons::process); both are re-exported here.

pub mod file_icons;
pub mod process;
pub mod tile;

use std::sync::OnceLock;

use egui::{Color32, FontFamily, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::pane::Axis;
use crate::render::FONT_ICONS;

use crate::ui::icons::file_icons::paint_glyph_ink;

pub use crate::ui::icons::process::{AGENTS_PROCESS, DIFF_PROCESS, EXPLORER_PROCESS, NOTE_PROCESS, PIPELINE_PROCESS, title_mark};
pub use crate::ui::icons::tile::{SIDEBAR_STACK_STEP, STACK_DEPTH, STACK_STEP, app_tile, check, header_glyph, icon_stack, pipeline_phase, sparkle};

/// Codicons (VS Code's icon set), from the embedded Nerd Font so the window chrome looks the
/// same whatever font the grid uses, on desktop and Android alike.
/// Each is drawn by its ink: the larger side of every one is this share of the icon rect, and
/// the ink is centered on it, so the header's buttons share one height and one center line.
const GLYPH_INK: f32 = 0.64;
const COD_ADD: char = '\u{ea60}';
const COD_CLOSE: char = '\u{ea76}';
const COD_MIC: char = '\u{ec12}';
const COD_MIC_FILLED: char = '\u{ec1c}';
/// An upright pin (the sticky pane). Codicons' plain `pin` (U+EB2B) is tilted.
const COD_PINNED: char = '\u{eba0}';
const COD_SCREEN_FULL: char = '\u{eb4c}';
const COD_SCREEN_NORMAL: char = '\u{eb4d}';
/// Two panes side by side (a vertical divider).
const COD_SPLIT_HORIZONTAL: char = '\u{eb56}';
/// Two panes stacked (a horizontal divider).
const COD_SPLIT_VERTICAL: char = '\u{eb57}';
const COD_TRASH: char = '\u{ea81}';
const COD_PLAY: char = '\u{eb2c}';
const COD_PAUSE: char = '\u{ead1}';

/// The font the codicons come from. Made once: naming a family allocates, cloning one doesn't.
fn icons_family() -> FontFamily {
    static FAMILY: OnceLock<FontFamily> = OnceLock::new();
    FAMILY.get_or_init(|| FontFamily::Name(FONT_ICONS.into())).clone()
}

/// The ink size codicons are drawn at in icon rect `r`.
fn codicon_side(r: Rect) -> f32 {
    r.width().min(r.height()) * GLYPH_INK
}

fn codicon(p: &Painter, r: Rect, c: Color32, ch: char) {
    paint_glyph_ink(p, icons_family(), r.center(), codicon_side(r), ch, c);
}

/// The Agents pane's section glyphs (codicons): a branch merging for Pipelines, a bell for
/// Needs you, a bolt for Working, a check for Done, a pause for Idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionGlyph {
    Pipelines,
    NeedsYou,
    Working,
    Done,
    Idle,
}

impl SectionGlyph {
    pub fn char(self) -> char {
        match self {
            SectionGlyph::Pipelines => '\u{eafe}', // git-merge
            SectionGlyph::NeedsYou => '\u{eaa2}',  // bell
            SectionGlyph::Working => '\u{ea86}',   // symbol-event (a bolt)
            SectionGlyph::Done => '\u{eab2}',      // check
            SectionGlyph::Idle => '\u{ead1}',      // debug-pause
        }
    }
}

/// Section glyph `g` in icon rect `r`, drawn as the other codicons are.
pub fn icon_section(p: &Painter, r: Rect, c: Color32, g: SectionGlyph) {
    codicon(p, r, c, g.char());
}

/// The edit menu's glyphs: codicons, but for Cut's scissors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditGlyph {
    Cut,
    Copy,
    Paste,
    SelectAll,
    SelectLine,
    Open,
    Search,
    Read,
}

impl EditGlyph {
    pub fn char(self) -> char {
        match self {
            EditGlyph::Cut => '\u{f0190}',       // content-cut, scissors (Material Design's: the codicons have none)
            EditGlyph::Copy => '\u{ebcc}',       // copy
            EditGlyph::Paste => '\u{eac0}',      // clippy (a clipboard)
            EditGlyph::SelectAll => '\u{ebb1}',  // check-all
            EditGlyph::SelectLine => '\u{eb85}', // list-selection
            EditGlyph::Open => '\u{eb14}',       // link-external
            EditGlyph::Search => '\u{ea6d}',     // search
            EditGlyph::Read => '\u{eaa4}',       // book
        }
    }
}

/// Edit glyph `g` in icon rect `r`, drawn as the other codicons are.
pub fn icon_edit(p: &Painter, r: Rect, c: Color32, g: EditGlyph) {
    codicon(p, r, c, g.char());
}

pub fn icon_close(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_CLOSE);
}

/// A microphone: filled while it's recording.
pub fn icon_mic(p: &Painter, r: Rect, c: Color32, filled: bool) {
    codicon(p, r, c, if filled { COD_MIC_FILLED } else { COD_MIC });
}

/// An eye (an agent being viewed): an almond outline around its pupil, a filled one when
/// `on`, a ring when not.
pub fn icon_eye(p: &Painter, r: Rect, c: Color32, on: bool) {
    let ctr = r.center();
    let w = r.width() / 2.0;
    let h = r.height() * 0.36;
    const N: usize = 10;
    // Two arcs meeting at the corners: the upper lid left to right, the lower one back.
    let lid = |t: f32, sign: f32| {
        let x = -w + 2.0 * w * t;
        ctr + Vec2::new(x, sign * h * (1.0 - (x / w).powi(2)))
    };
    let mut pts: Vec<Pos2> = (0..=N).map(|i| lid(i as f32 / N as f32, -1.0)).collect();
    pts.extend((1..N).map(|i| lid(1.0 - i as f32 / N as f32, 1.0)));
    p.add(Shape::closed_line(pts, Stroke::new(1.3_f32, c)));
    let pupil = h * 0.62;
    if on {
        p.circle_filled(ctr, pupil, c);
    } else {
        p.circle_stroke(ctr, pupil - 0.4, Stroke::new(1.2_f32, c));
    }
}

/// An upright pin. Pinned or not, it's the same pin: the button's colour tells them apart.
pub fn icon_pin(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_PINNED);
}

pub fn icon_split(p: &Painter, r: Rect, c: Color32, axis: Axis) {
    let ch = match axis {
        Axis::Horizontal => COD_SPLIT_HORIZONTAL,
        Axis::Vertical => COD_SPLIT_VERTICAL,
    };
    codicon(p, r, c, ch);
}

pub fn icon_zoom(p: &Painter, r: Rect, c: Color32, zoomed: bool) {
    codicon(p, r, c, if zoomed { COD_SCREEN_NORMAL } else { COD_SCREEN_FULL });
}

pub fn icon_plus(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_ADD);
}

/// Three dots, one above the other (more options), as tall as the Agents pane's chevron in a 9-point `r`.
pub fn icon_more_vertical(p: &Painter, r: Rect, c: Color32) {
    let radius = r.height() * 0.125;
    let step = r.height() / 2.0 - radius;
    for k in [-1.0, 0.0, 1.0] {
        p.circle_filled(r.center() + Vec2::new(0.0, step * k), radius, c);
    }
}

/// A play triangle.
pub fn icon_play(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_PLAY);
}

/// Two pause bars.
pub fn icon_pause(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_PAUSE);
}

/// A trash can (delete).
pub fn icon_trash(p: &Painter, r: Rect, c: Color32) {
    codicon(p, r, c, COD_TRASH);
}

/// A filled folder: a tab on the upper left and a body below it.
pub fn icon_folder(p: &Painter, r: Rect, c: Color32) {
    let tab_h = (r.height() * 0.22).max(2.0);
    let tab = Rect::from_min_size(r.min, Vec2::new(r.width() * 0.45, tab_h + 2.0));
    p.rect_filled(tab, 1.5, c);
    let body = Rect::from_min_max(Pos2::new(r.left(), r.top() + tab_h), r.max);
    p.rect_filled(body, 2, c);
    // A faint highlight on the front flap gives it some depth.
    let flap = Rect::from_min_max(Pos2::new(body.left(), body.top() + body.height() * 0.3), body.max);
    p.rect_filled(flap, 2, Color32::from_white_alpha(28));
}

/// An outlined page with a folded top-right corner.
pub fn icon_file(p: &Painter, r: Rect, c: Color32) {
    let w = r.height() * 0.78;
    let r = Rect::from_center_size(r.center(), Vec2::new(w, r.height()));
    let fold = w * 0.35;
    let s = Stroke::new(1.2_f32, c);
    let pts = vec![r.left_top(), Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right(), r.top() + fold), r.right_bottom(), r.left_bottom()];
    p.add(Shape::closed_line(pts, s));
    p.add(Shape::line(
        vec![Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right() - fold, r.top() + fold), Pos2::new(r.right(), r.top() + fold)],
        s,
    ));
}

/// A note's page: an outline with a folded corner and two short lines of text.
pub fn icon_note_page(p: &Painter, r: Rect, c: Color32) {
    let h = r.height().min(r.width() * 1.25);
    let w = h * 0.8;
    let r = Rect::from_center_size(r.center(), Vec2::new(w, h));
    let fold = w * 0.38;
    let s = Stroke::new(1.2_f32, c);
    let pts = vec![r.left_top(), Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right(), r.top() + fold), r.right_bottom(), r.left_bottom()];
    p.add(Shape::closed_line(pts, s));
    p.add(Shape::line(
        vec![Pos2::new(r.right() - fold, r.top()), Pos2::new(r.right() - fold, r.top() + fold), Pos2::new(r.right(), r.top() + fold)],
        s,
    ));
    for k in 0..2 {
        let y = r.top() + h * (0.58 + 0.2 * k as f32);
        let end = if k == 0 { r.right() - w * 0.22 } else { r.right() - w * 0.4 };
        p.add(Shape::line_segment([Pos2::new(r.left() + w * 0.22, y), Pos2::new(end, y)], s));
    }
}

/// The Notes group's glyph: two offset pages, the back one's edge showing up and to the
/// right of the front one.
pub fn icon_note_stack(p: &Painter, r: Rect, c: Color32) {
    let h = r.height().min(r.width() * 1.25) * 0.86;
    let w = h * 0.8;
    let off = h * 0.14;
    let total = Vec2::new(w + off, h + off);
    let origin = r.center() - total / 2.0;
    let s = Stroke::new(1.2_f32, c);
    let front = Rect::from_min_size(Pos2::new(origin.x, origin.y + off), Vec2::new(w, h));
    // The back page's top and right edges, from the front page's top-left corner's row.
    let back_left = origin.x + off;
    let back_top = origin.y;
    p.add(Shape::line(
        vec![
            Pos2::new(back_left, front.top()),
            Pos2::new(back_left, back_top),
            Pos2::new(back_left + w, back_top),
            Pos2::new(back_left + w, back_top + h),
        ],
        s,
    ));
    p.add(Shape::line_segment([Pos2::new(front.right(), back_top + h), Pos2::new(back_left + w, back_top + h)], s));
    p.add(Shape::rect_stroke(front, 1.5, s, StrokeKind::Inside));
    for k in 0..2 {
        let y = front.top() + h * (0.4 + 0.22 * k as f32);
        p.add(Shape::line_segment([Pos2::new(front.left() + w * 0.22, y), Pos2::new(front.right() - w * (0.22 + 0.18 * k as f32), y)], s));
    }
}

/// "New note": a dashed rounded square with a small `+` in it.
pub fn icon_note_new(p: &Painter, r: Rect, c: Color32) {
    let side = r.width().min(r.height());
    let sq = Rect::from_center_size(r.center(), Vec2::splat(side)).shrink(0.6);
    let s = Stroke::new(1.2_f32, c);
    let radius = 6.0_f32.min(side / 3.0);
    let k = radius * 0.5;
    // The outline as a path: four sides and four quarter arcs, dashed.
    let mut path: Vec<Pos2> = Vec::new();
    let corners = [
        (Pos2::new(sq.right() - radius, sq.top() + radius), -std::f32::consts::FRAC_PI_2),
        (Pos2::new(sq.right() - radius, sq.bottom() - radius), 0.0),
        (Pos2::new(sq.left() + radius, sq.bottom() - radius), std::f32::consts::FRAC_PI_2),
        (Pos2::new(sq.left() + radius, sq.top() + radius), std::f32::consts::PI),
    ];
    for (centre, start) in corners {
        for i in 0..=6 {
            let a = start + std::f32::consts::FRAC_PI_2 * i as f32 / 6.0;
            path.push(centre + radius * Vec2::new(a.cos(), a.sin()));
        }
    }
    path.push(path[0]);
    p.extend(Shape::dashed_line(&path, s, 3.0, 2.5));
    let m = r.center();
    let arm = (side * 0.2).max(k);
    p.add(Shape::line_segment([m - Vec2::new(arm, 0.0), m + Vec2::new(arm, 0.0)], s));
    p.add(Shape::line_segment([m - Vec2::new(0.0, arm), m + Vec2::new(0.0, arm)], s));
}

/// An upward chevron (parent folder).
pub fn icon_chevron_up(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let k = r.width() * 0.4;
    let ctr = r.center() + Vec2::new(0.0, k * 0.3);
    p.add(Shape::line(vec![ctr + Vec2::new(-k, 0.0), ctr + Vec2::new(0.0, -k), ctr + Vec2::new(k, 0.0)], s));
}

/// A left-pointing chevron (Back).
pub fn icon_chevron_left(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let k = r.width() * 0.4;
    let ctr = r.center() + Vec2::new(-k * 0.3, 0.0);
    p.add(Shape::line(vec![ctr + Vec2::new(k * 0.75, -k), ctr + Vec2::new(-k * 0.25, 0.0), ctr + Vec2::new(k * 0.75, k)], s));
}

/// A right-pointing chevron (Forward).
pub fn icon_chevron_right(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.5_f32, c);
    let k = r.width() * 0.4;
    let ctr = r.center() + Vec2::new(k * 0.3, 0.0);
    p.add(Shape::line(vec![ctr + Vec2::new(-k * 0.75, -k), ctr + Vec2::new(k * 0.25, 0.0), ctr + Vec2::new(-k * 0.75, k)], s));
}

/// Three horizontal lines with leading dots (list view).
pub fn icon_list(p: &Painter, r: Rect, c: Color32) {
    let s = Stroke::new(1.3_f32, c);
    for k in 0..3 {
        let y = r.top() + r.height() * (0.2 + 0.3 * k as f32);
        p.circle_filled(Pos2::new(r.left() + 1.5, y), 1.2, c);
        p.line_segment([Pos2::new(r.left() + 5.0, y), Pos2::new(r.right(), y)], s);
    }
}

/// A 2×2 block of rounded squares (grid view).
pub fn icon_grid(p: &Painter, r: Rect, c: Color32) {
    let gap = r.width() * 0.16;
    let cell = (r.width() - gap) / 2.0;
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let min = r.min + Vec2::new(x * (cell + gap), y * (cell + gap));
        p.rect_stroke(Rect::from_min_size(min, Vec2::splat(cell)), 1.5, Stroke::new(1.2_f32, c), StrokeKind::Inside);
    }
}

/// A tree connector from a parent down to the row in `r` (an outline view's `└` when
/// `last`, else its `├`): a line down `r`'s left edge from the top, turning with a rounded
/// elbow into an arm out to `r`'s right edge at its middle; when not `last` the line also
/// carries on to the bottom, to the next row. `r` spans the row's height, so stacked rows'
/// connectors join into one line. Drawn on the device's pixel grid ([`branch_geometry`]).
///
/// Its line is drawn only from `top` to `bottom` (a moving connector's piece, fitted to the
/// pieces above and below it, see `agents::view::connectors`): the elbow and arm stay where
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

/// Two overlapping rounded squares (copy): the front one whole, the back one only where
/// the front doesn't cover it.
pub fn icon_copy(p: &Painter, r: Rect, c: Color32) {
    let s = r.width().min(r.height());
    let o = r.center() - Vec2::splat(s / 2.0);
    let at = |x: f32, y: f32| o + Vec2::new(x, y) * s;
    let stroke = Stroke::new(1.3_f32, c);
    p.rect_stroke(Rect::from_min_max(at(0.0, 0.32), at(0.68, 1.0)), 1.5, stroke, StrokeKind::Inside);
    p.add(Shape::line(vec![at(0.32, 0.32), at(0.32, 0.0), at(1.0, 0.0), at(1.0, 0.68), at(0.68, 0.68)], stroke));
}

/// A check mark alone (copied).
pub fn icon_tick(p: &Painter, r: Rect, c: Color32) {
    let s = r.width().min(r.height());
    let ctr = r.center();
    let at = |x: f32, y: f32| ctr + Vec2::new(x, y) * s;
    p.add(Shape::line(vec![at(-0.3, 0.0), at(-0.08, 0.24), at(0.32, -0.22)], Stroke::new(1.6_f32, c)));
}

/// A round selection check: an outline when off, a filled disc with a tick when on.
pub fn icon_check(p: &Painter, r: Rect, c: Color32, on: bool) {
    let ctr = r.center();
    let rad = r.width().min(r.height()) / 2.0;
    if on {
        p.circle_filled(ctr, rad, c);
        let k = rad * 0.5;
        let s = Stroke::new(1.6_f32, Color32::WHITE);
        p.add(Shape::line(vec![ctr + Vec2::new(-k, 0.0), ctr + Vec2::new(-k * 0.25, k * 0.7), ctr + Vec2::new(k, -k * 0.6)], s));
    } else {
        p.circle_filled(ctr, rad, Color32::from_black_alpha(60));
        p.circle_stroke(ctr, rad - 0.6, Stroke::new(1.2_f32, c));
    }
}

/// A keyboard: a rounded outline with two rows of keys and a space bar.
pub fn icon_keyboard(p: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let body = Rect::from_center_size(r.center(), Vec2::new(w, w * 0.64));
    p.rect_stroke(body, (w * 0.14) as u8, Stroke::new(1.5_f32, c), StrokeKind::Middle);

    // Keys: two rows of five, then a space bar, laid out inside the outline's padding.
    let pad = w * 0.16;
    let inner = body.shrink2(Vec2::new(pad, pad * 0.85));
    let key = w * 0.085;
    let row_gap = (inner.height() - key * 3.0) / 2.0;
    for row in 0..2 {
        let y = inner.top() + key / 2.0 + row as f32 * (key + row_gap);
        let step = (inner.width() - key) / 4.0;
        for col in 0..5 {
            let x = inner.left() + key / 2.0 + col as f32 * step;
            p.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::splat(key)), 1, c);
        }
    }
    let space_w = inner.width() * 0.56;
    let space = Rect::from_center_size(Pos2::new(inner.center().x, inner.bottom() - key / 2.0), Vec2::new(space_w, key));
    p.rect_filled(space, 1, c);
}

/// A keyboard with a small down chevron under it: put the keyboard away (as iOS's dismiss key).
pub fn icon_keyboard_hide(p: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let kb = Rect::from_center_size(r.center() - Vec2::new(0.0, w * 0.12), Vec2::splat(w * 0.92));
    icon_keyboard(p, kb, c);
    let k = w * 0.11;
    let tip = Pos2::new(r.center().x, r.center().y + w * 0.44);
    p.add(Shape::line(vec![tip + Vec2::new(-k * 1.3, -k), tip, tip + Vec2::new(k * 1.3, -k)], Stroke::new(1.5_f32, c)));
}

/// The Control key's mark (⌃): a wide, shallow caret.
pub fn icon_control(p: &Painter, r: Rect, c: Color32) {
    let w = r.width();
    let ctr = r.center() + Vec2::new(0.0, w * 0.06);
    let (dx, dy) = (w * 0.34, w * 0.26);
    let s = Stroke::new(1.8_f32, c);
    p.add(Shape::line(vec![ctr + Vec2::new(-dx, dy / 2.0), ctr + Vec2::new(0.0, -dy / 2.0), ctr + Vec2::new(dx, dy / 2.0)], s));
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// A context whose icon font is the embedded one, at `ppp` pixels per point.
    fn icons_ctx(ppp: f32) -> egui::Context {
        let font = include_bytes!("../../../assets/fonts/JetBrainsMonoNLNerdFontMono-Regular.ttf");
        let mut defs = egui::FontDefinitions::default();
        defs.font_data.insert("nerd".into(), std::sync::Arc::new(egui::FontData::from_static(font)));
        defs.families.insert(icons_family(), vec!["nerd".into()]);
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        ctx.set_pixels_per_point(ppp);
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    /// Every pane header icon, drawn in the same icon rect, has the same ink height and the
    /// same ink center: in the desktop's and mobile mode's rects, at 1x and 2x.
    #[test]
    fn header_icons_share_one_height_and_center() {
        use crate::ui::icons::file_icons::{ink_placement, ink_ratio};
        let header = [COD_CLOSE, COD_SCREEN_FULL, COD_SCREEN_NORMAL, COD_SPLIT_VERTICAL, COD_SPLIT_HORIZONTAL, COD_MIC, COD_MIC_FILLED, COD_PINNED];
        for ppp in [1.0, 2.0] {
            let ctx = icons_ctx(ppp);
            // The desktop's icon rect (a 28px button less 4.5 each side) and mobile mode's (36, 7).
            for (side, center) in [(19.0, Pos2::new(100.0, 40.5)), (22.0, Pos2::new(300.25, 41.0))] {
                let r = Rect::from_center_size(center, Vec2::splat(side));
                let target = codicon_side(r);
                let mut heights = Vec::new();
                for ch in header {
                    let (galley, origin) = ink_placement(&ctx, icons_family(), r.center(), target, ch);
                    let size = galley.job.sections[0].format.font_id.size;
                    let what = format!("U+{:x} in {side}px at {ppp}x", ch as u32);
                    // The outline's own height, and the bitmap drawn: it can be one (anti-aliased)
                    // pixel taller where the outline's edges fall between pixels.
                    let ink = ink_ratio(&ctx, &icons_family(), ch);
                    let height = ink.height() * size;
                    assert!((height - (target * ppp).round() / ppp).abs() <= 0.5, "{what}: ink {height} tall, for {target}");
                    heights.push(height);
                    let drawn = galley.mesh_bounds.translate(origin.to_vec2());
                    assert!(
                        drawn.height() >= height - 0.5 && drawn.height() <= height + 1.0 / ppp + 0.5,
                        "{what}: drawn {drawn:?}, ink {height} tall"
                    );
                    assert!((drawn.center() - r.center()).length() <= 0.5 * 2f32.sqrt(), "{what}: drawn {drawn:?}, centered on {:?}", r.center());
                    // On the pixel grid.
                    for v in [drawn.min.x, drawn.min.y] {
                        assert!(((v * ppp).round() - v * ppp).abs() < 1e-3, "{what}: {drawn:?} is between pixels");
                    }
                }
                let (lo, hi) = heights.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)));
                assert!(hi - lo <= 0.5, "in {side}px at {ppp}x, ink heights {heights:?}");
            }
        }
    }

    /// Cut's glyph is a pair of scissors the embedded font really has: about as tall as
    /// wide, not the flat dash it was.
    #[test]
    fn cut_is_scissors_the_embedded_font_has() {
        use crate::ui::icons::file_icons::ink_ratio;
        let ch = EditGlyph::Cut.char();
        assert_eq!(ch, '\u{f0190}');
        let ctx = icons_ctx(1.0);
        assert!(ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::new(16.0, icons_family()), ch)));
        let ink = ink_ratio(&ctx, &icons_family(), ch);
        let aspect = ink.height() / ink.width();
        assert!((0.8..=1.25).contains(&aspect), "ink {ink:?}");
    }
}
