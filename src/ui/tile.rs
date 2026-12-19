//! Glossy per-process app tiles (tab icons and the pane-icon deck) and their round twin (the
//! Agents pane's avatars), and the glyphs drawn on them and in pane headers.

use egui::epaint::{PathShape, Shadow};
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::ui::file_icons::paint_glyph;
use crate::ui::glide::Lerp;
use crate::ui::icons::icon_folder;
use crate::ui::paint::{bold, top_radius};
#[cfg(doc)]
use crate::ui::process::title_mark;
use crate::ui::process::{AGENTS_PROCESS, DIFF_PROCESS, Kind, PIPELINE_PROCESS, initial, kind};

/// The Git logo (Devicons' "git"), for Changes panes.
const GIT_LOGO: char = '\u{e702}';

/// Base color for a process' tile.
fn tile_color(process: &str) -> Color32 {
    match process {
        "node" | "nodejs" | "npm" | "npx" | "pnpm" | "yarn" => Color32::from_rgb(0x3c, 0x87, 0x3a),
        "deno" => Color32::from_rgb(0x30, 0x30, 0x34),
        "bun" => Color32::from_rgb(0xf4, 0xe6, 0xc9),
        "python" | "python3" | "ipython" => Color32::from_rgb(0x35, 0x72, 0xa5),
        "nvim" | "vim" | "vi" => Color32::from_rgb(0x4e, 0x9a, 0x3e),
        "git" | "lazygit" | "tig" | "gitui" | DIFF_PROCESS => Color32::from_rgb(0xe8, 0x4e, 0x31),
        "claude" => Color32::from_rgb(0xd9, 0x77, 0x57),
        "codex" => Color32::from_rgb(0xf2, 0xf2, 0xf2),
        AGENTS_PROCESS => Color32::from_rgb(0x5e, 0x5c, 0xe6),
        PIPELINE_PROCESS => Color32::from_rgb(0x30, 0xa4, 0x8c),
        "cargo" | "rustc" => Color32::from_rgb(0xb7, 0x41, 0x0e),
        "go" => Color32::from_rgb(0x00, 0xad, 0xd8),
        "htop" | "btop" | "top" => Color32::from_rgb(0x6d, 0x4a, 0xd6),
        "ssh" | "mosh" => Color32::from_rgb(0x25, 0x63, 0xeb),
        "docker" => Color32::from_rgb(0x1d, 0x63, 0xed),
        _ => {
            let hash = process.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
            const PALETTE: [Color32; 6] = [
                Color32::from_rgb(0x3b, 0x82, 0xf6),
                Color32::from_rgb(0x10, 0xb9, 0x81),
                Color32::from_rgb(0xf5, 0x9e, 0x0b),
                Color32::from_rgb(0xec, 0x48, 0x99),
                Color32::from_rgb(0x8b, 0x5c, 0xf6),
                Color32::from_rgb(0x06, 0xb6, 0xd4),
            ];
            PALETTE[hash as usize % PALETTE.len()]
        }
    }
}

fn is_light(c: Color32) -> bool {
    (c.r() as u32 * 299 + c.g() as u32 * 587 + c.b() as u32 * 114) / 1000 > 170
}

/// A glossy, iOS-style app tile representing the process running in a tab.
///
/// `r` may be narrower than it is tall (a card mid-flip); the glyph then shrinks and fades
/// with the squash instead of spilling past the tile's edges.
/// `mark` (see [`title_mark`]) replaces the tile's own glyph. `phase` (see [`pipeline_phase`])
/// is where a running pipeline's glyph is in its cycle; `None` draws it at rest.
pub fn app_tile(p: &Painter, r: Rect, process: &str, mark: Option<&str>, phase: Option<f32>) {
    tile(p, r, process, mark, phase, (r.width().min(r.height()) * 0.26) as u8, false);
}

/// [`app_tile`]'s colors and glyph in a circle: a round avatar for an agent (a pipeline's
/// stays a rounded square). It's still, so it takes no phase.
pub fn app_avatar(p: &Painter, r: Rect, process: &str, mark: Option<&str>) {
    tile(p, r, process, mark, None, (r.width().min(r.height()) / 2.0) as u8, true);
}

/// A tile `r` with corners `radius` points round; `round`, a circle (its gloss then a half
/// disc, as a rect's top corners can't round past half its height).
fn tile(p: &Painter, r: Rect, process: &str, mark: Option<&str>, phase: Option<f32>, radius: u8, round: bool) {
    let k = kind(process);
    let base = match k {
        Kind::Shell => Color32::from_rgb(0x22, 0x22, 0x25),
        Kind::Folder => Color32::from_rgb(0x2f, 0x7c, 0xf6),
        _ => tile_color(process),
    };
    let shadow = Shadow { offset: [0, 1], blur: 3, spread: 0, color: Color32::from_black_alpha(90) };
    p.add(shadow.as_shape(r, radius));
    p.rect_filled(r, radius, base);
    // Gloss: lighter upper half, darker lower edge.
    let gloss = Color32::from_white_alpha(if is_light(base) { 40 } else { 22 });
    if round {
        p.add(PathShape::convex_polygon(upper_half_disc(r.center(), r.width().min(r.height()) / 2.0), gloss, Stroke::NONE));
    } else {
        let upper = Rect::from_min_max(r.min, Pos2::new(r.right(), r.center().y));
        p.rect_filled(upper, top_radius(radius), gloss);
    }
    p.rect_stroke(r, radius, Stroke::new(1.0_f32, Color32::from_white_alpha(38)), StrokeKind::Inside);

    // The glyph lives in a centered square; a squashed tile shrinks and fades it.
    let squash = (r.width() / r.height()).clamp(0.0, 1.0);
    if squash < 0.05 {
        return;
    }
    let mut p = p.clone();
    p.multiply_opacity(squash * squash);
    let r = Rect::from_center_size(r.center(), Vec2::splat(r.width().min(r.height())));

    let fg = if is_light(base) { Color32::from_rgb(0x1c, 0x1c, 0x1e) } else { Color32::WHITE };
    if let Some(mark) = mark {
        p.text(r.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, mark, bold(r.height() * 0.58), fg);
        return;
    }
    match k {
        Kind::Shell => {
            // ">_" prompt glyph.
            let s = r.width();
            let o = r.left_top();
            let stroke = Stroke::new((s * 0.09).max(1.3), Color32::from_rgb(0x6e, 0xe0, 0x8a));
            p.add(Shape::line(vec![o + Vec2::new(s * 0.24, s * 0.32), o + Vec2::new(s * 0.44, s * 0.5), o + Vec2::new(s * 0.24, s * 0.68)], stroke));
            p.line_segment(
                [o + Vec2::new(s * 0.5, s * 0.7), o + Vec2::new(s * 0.76, s * 0.7)],
                Stroke::new((s * 0.09).max(1.3), Color32::from_white_alpha(230)),
            );
        }
        Kind::Node => hexagon(&p, r.center(), r.width() * 0.3, Stroke::new((r.width() * 0.08).max(1.2), fg), None),
        Kind::Folder => icon_folder(&p, Rect::from_center_size(r.center(), Vec2::new(r.width() * 0.6, r.height() * 0.48)), fg),
        Kind::Diff => paint_glyph(&p, r.center(), r.width() * 0.56, GIT_LOGO, fg),
        Kind::Agents => sparkles(&p, r, fg),
        Kind::Pipeline => steps(&p, r, fg, phase),
        Kind::Other => {
            p.text(r.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, initial(process), bold(r.height() * 0.58), fg);
        }
    }
}

/// The upper half of the disc at `c`, `radius` round, clockwise from its left end.
fn upper_half_disc(c: Pos2, radius: f32) -> Vec<Pos2> {
    const STEPS: usize = 24;
    (0..=STEPS)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / STEPS as f32);
            c + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect()
}

/// The first `t` (0 to 1) of the polyline through `points`, by length.
fn polyline_prefix(points: &[Pos2], t: f32) -> Vec<Pos2> {
    let total: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * t.clamp(0.0, 1.0);
    let mut out = Vec::with_capacity(points.len());
    let Some(&first) = points.first() else { return out };
    out.push(first);
    for w in points.windows(2) {
        let d = w[0].distance(w[1]);
        if left >= d {
            out.push(w[1]);
            left -= d;
        } else {
            if left > 0.0 {
                out.push(w[0] + (w[1] - w[0]) * (left / d));
            }
            break;
        }
    }
    out
}

/// A check mark centred on `at`, `scale` times the 1-point design (about 8 points wide), its
/// stroke drawn in from the left `drawn` (0 to 1) of the way.
pub fn check(p: &Painter, at: Pos2, scale: f32, stroke: Stroke, drawn: f32) {
    let pts = [at + Vec2::new(-3.5, 0.2) * scale, at + Vec2::new(-1.0, 2.8) * scale, at + Vec2::new(3.8, -2.6) * scale];
    let shown = polyline_prefix(&pts, drawn);
    if shown.len() > 1 {
        p.add(Shape::line(shown, stroke));
    }
}

/// Visible depth of the pane-icon deck; cards further back are hidden.
pub const STACK_DEPTH: f32 = 3.0;
/// How far each card behind the top one peeks out (right and up), in the title bar.
pub const STACK_STEP: Vec2 = Vec2::new(3.0, -1.5);
/// The same in the sidebar: fanned out wider, so the deck's shuffle reads at a glance.
pub const SIDEBAR_STACK_STEP: Vec2 = Vec2::new(9.0, -6.0);

/// Placement of a resting card at fractional depth `t` (0 = top): (offset, scale, opacity).
fn stack_rest(t: f32, step: Vec2) -> (Vec2, f32, f32) {
    let mut alpha = 1.0 - 0.3 * t.min(2.0);
    if t > 2.0 {
        // Fade out entirely on the way to depth 3, so at most 3 cards ever show.
        alpha *= (STACK_DEPTH - t).max(0.0);
    }
    (step * t, 1.0 - 0.12 * t, alpha)
}

/// A deck of app tiles, one per pane, with the focused pane on top.
///
/// `cards` holds `(process, mark, phase, depth)` for every pane of the tab, where depth is a continuous
/// position in `[0, n)` (0 = top). A card between `n - 1` and `n` is mid-flip: travelling
/// between the top of the deck and the back, squashing like a card turned edge-on. Each card
/// behind the top one is offset by another `step`.
pub fn icon_stack(p: &Painter, r: Rect, cards: &[(&str, Option<&str>, Option<f32>, f32)], step: Vec2) {
    use std::f32::consts::PI;
    let n = cards.len() as f32;
    // (z-order key, rect, opacity, card); larger keys are painted first (further back).
    let mut draws: Vec<(f32, Rect, f32, usize)> = Vec::with_capacity(cards.len());
    for (i, &(_, _, _, depth)) in cards.iter().enumerate() {
        let (offset, scale, alpha, width, z) = if n > 1.0 && depth > n - 1.0 {
            // u: 0 = on top, 1 = resting at the back.
            let u = (n - depth).clamp(0.0, 1.0);
            let (back_off, back_scale, back_alpha) = stack_rest(n - 1.0, step);
            let lerp = |a: f32, b: f32| a + (b - a) * u;
            // Swings out to the left as it flips, as far as the deck fans out to the right.
            let slide = Vec2::new(-1.33 * step.x * (PI * u).sin(), 0.0);
            let flip = (PI * u).cos().abs();
            // In front while turning away, behind once it has turned over.
            let z = if u < 0.5 { -1.0 } else { n };
            (back_off * u + slide, lerp(1.0, back_scale), lerp(1.0, back_alpha), flip, z)
        } else if depth < STACK_DEPTH {
            let (o, s, a) = stack_rest(depth, step);
            (o, s, a, 1.0, depth)
        } else {
            continue;
        };
        if alpha <= 0.01 {
            continue;
        }
        let size = r.size() * scale;
        let rect = Rect::from_center_size(r.center() + offset, Vec2::new(size.x * width, size.y));
        draws.push((z, rect, alpha, i));
    }
    draws.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, rect, alpha, i) in draws {
        let (process, mark, phase, _) = cards[i];
        let mut p = p.clone();
        p.multiply_opacity(alpha);
        app_tile(&p, rect, process, mark, phase);
    }
}

/// Small monochrome glyph used in pane headers (like SF Symbols in the reference).
pub fn header_glyph(p: &Painter, r: Rect, process: &str, mark: Option<&str>, color: Color32) {
    if let Some(mark) = mark {
        p.text(r.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, mark, bold(r.height() * 1.05), color);
        return;
    }
    match kind(process) {
        Kind::Node => hexagon(p, r.center(), r.width() * 0.48, Stroke::NONE, Some(color)),
        Kind::Folder => icon_folder(p, Rect::from_center_size(r.center(), Vec2::new(r.width(), r.height() * 0.82)), color),
        Kind::Diff => paint_glyph(p, r.center(), r.width() * 1.05, GIT_LOGO, color),
        Kind::Agents => sparkles(p, r.expand(r.width() * 0.2), color),
        Kind::Pipeline => steps(p, r.expand(r.width() * 0.15), color, None),
        Kind::Shell => {
            let rr = Rect::from_center_size(r.center(), Vec2::new(r.width(), r.height() * 0.82));
            p.rect_filled(rr, 3, color);
            let s = r.width();
            let o = rr.left_top();
            let bg = Color32::from_rgb(0x24, 0x20, 0x24);
            let stroke = Stroke::new(1.4_f32, bg);
            p.add(Shape::line(vec![o + Vec2::new(s * 0.22, s * 0.22), o + Vec2::new(s * 0.4, s * 0.4), o + Vec2::new(s * 0.22, s * 0.58)], stroke));
            p.line_segment([o + Vec2::new(s * 0.48, s * 0.6), o + Vec2::new(s * 0.75, s * 0.6)], stroke);
        }
        Kind::Other => {
            p.circle_filled(r.center(), r.width() * 0.5, color);
            let letter = initial(process);
            p.text(r.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, letter, bold(r.height() * 0.62), Color32::from_rgb(0x24, 0x20, 0x24));
        }
    }
}

/// A four-pointed sparkle centered at `c`, `radius` to its tips: four slim kites meeting in
/// the middle (each one convex, so it fills with clean anti-aliased edges).
pub fn sparkle(p: &Painter, c: Pos2, radius: f32, color: Color32) {
    let waist = radius * 0.2;
    for i in 0..4 {
        let a = std::f32::consts::FRAC_PI_2 * i as f32;
        let dir = |a: f32, len: f32| c + Vec2::new(a.cos(), a.sin()) * len;
        let q = std::f32::consts::FRAC_PI_4;
        p.add(PathShape::convex_polygon(vec![c, dir(a - q, waist), dir(a, radius), dir(a + q, waist)], color, Stroke::NONE));
    }
}

/// The Agents glyph: a large sparkle with a small one at its upper right.
fn sparkles(p: &Painter, r: Rect, color: Color32) {
    let s = r.width().min(r.height());
    sparkle(p, r.center() + Vec2::new(-s * 0.06, s * 0.06), s * 0.3, color);
    sparkle(p, r.center() + Vec2::new(s * 0.22, -s * 0.22), s * 0.12, color);
}

/// How long a running pipeline's highlight takes to travel along its steps and back.
pub const PIPELINE_CYCLE: f64 = 2.2;

/// Where a running pipeline's glyph is in its cycle at `time` (seconds): 0 to 1.
pub fn pipeline_phase(time: f64) -> f32 {
    (time / PIPELINE_CYCLE).rem_euclid(1.0) as f32
}

/// The share of a cycle the highlight rests at each end (on the last dot at the turn, and on
/// the first as the cycle closes and the next opens).
const STEPS_HOLD: f32 = 0.05;

/// Where the highlight is along the steps (0 = first dot, 2 = last) at `phase`: out to the
/// last dot over the first half of the cycle and back over the second, eased each way, so one
/// cycle ends where the next begins.
fn steps_highlight(phase: f32) -> f32 {
    let phase = phase.clamp(0.0, 1.0);
    let half = (phase.min(1.0 - phase) * 2.0 - STEPS_HOLD * 2.0) / (1.0 - STEPS_HOLD * 4.0);
    2.0 * super::glide::ease_in_out(half)
}

/// How lit dot `i` is with the highlight at `pos`: 1 under it, easing to 0 a dot away.
fn steps_glow(pos: f32, i: usize) -> f32 {
    super::glide::smoothstep(1.0 - (pos - i as f32).abs())
}

/// A pipeline: three steps joined by a line, the first two done (filled), the last to come.
/// With a `phase` (it's running), a highlight travels along them and back: each dot in turn
/// swells and brightens, and the line is lit from the first dot up to it.
fn steps(p: &Painter, r: Rect, color: Color32, phase: Option<f32>) {
    let s = r.width().min(r.height());
    let y = r.center().y;
    let xs = [-0.27, 0.0, 0.27].map(|f| r.center().x + s * f);
    let radius = s * 0.085;
    let stroke = Stroke::new((s * 0.055).max(1.0), color);
    let Some(phase) = phase else {
        p.line_segment([Pos2::new(xs[0] + radius, y), Pos2::new(xs[2] - radius, y)], stroke);
        p.circle_filled(Pos2::new(xs[0], y), radius, color);
        p.circle_filled(Pos2::new(xs[1], y), radius, color);
        p.circle_stroke(Pos2::new(xs[2], y), radius, stroke);
        return;
    };
    let pos = steps_highlight(phase);
    let dim = color.gamma_multiply(0.55);
    // The line: dim, then lit from the first dot up to the highlight.
    p.line_segment([Pos2::new(xs[0] + radius, y), Pos2::new(xs[2] - radius, y)], Stroke::new(stroke.width, dim));
    let head = xs[0] + (xs[2] - xs[0]) * pos / 2.0;
    if head > xs[0] + radius {
        p.line_segment([Pos2::new(xs[0] + radius, y), Pos2::new(head.min(xs[2] - radius), y)], Stroke::new(stroke.width, color));
    }
    for (i, &x) in xs.iter().enumerate() {
        let glow = steps_glow(pos, i);
        let at = Pos2::new(x, y);
        let rad = radius * (1.0 + 0.3 * glow);
        let c = Color32::lerp(dim, color, glow.max(if i < 2 { 0.3 } else { 0.0 }));
        if i < 2 {
            p.circle_filled(at, rad, c);
        } else {
            // The step to come fills in while the highlight is on it.
            p.circle_stroke(at, rad, Stroke::new(stroke.width, c));
            if glow > 0.0 {
                p.circle_filled(at, rad, color.gamma_multiply(glow));
            }
        }
    }
}

fn hexagon(p: &Painter, c: Pos2, radius: f32, stroke: Stroke, fill: Option<Color32>) {
    let pts: Vec<Pos2> = (0..6)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_3 * i as f32 + std::f32::consts::FRAC_PI_6;
            c + Vec2::new(a.cos(), a.sin()) * radius
        })
        .collect();
    match fill {
        Some(f) => p.add(Shape::Path(PathShape::convex_polygon(pts, f, stroke))),
        None => p.add(Shape::closed_line(pts, stroke)),
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_avatar_is_drawn_round_and_within_its_rect() {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let r = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::splat(32.0));
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            app_avatar(&p, r, "claude", None);
        });
        assert!(!out.shapes.is_empty());
        let mut rects = Vec::new();
        for s in &out.shapes {
            collect_rects(&s.shape, &mut rects);
        }
        assert!(!rects.is_empty());
        for (rect, radius) in rects {
            assert!(rect.width() <= r.width() + 0.01, "{rect:?} wider than the avatar");
            assert!(radius >= (rect.height().min(rect.width()) / 2.0).floor() as u8, "{rect:?} has corners {radius}, not round");
        }
    }

    fn collect_rects(s: &Shape, out: &mut Vec<(Rect, u8)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| collect_rects(s, out)),
            Shape::Rect(r) => out.push((r.rect, r.corner_radius.nw)),
            _ => {}
        }
    }

    /// A round avatar's gloss is its upper half and stays inside the circle: no square
    /// corners stick out above it.
    #[test]
    fn a_round_avatars_gloss_is_its_upper_half_disc() {
        let c = Pos2::new(16.0, 16.0);
        let pts = upper_half_disc(c, 16.0);
        assert!(pts.iter().all(|p| (p.distance(c) - 16.0).abs() < 1e-3 && p.y <= c.y + 1e-3), "{pts:?}");
        let near = |a: Pos2, b: Pos2| a.distance(b) < 1e-3;
        assert!(near(pts[0], Pos2::new(0.0, 16.0)) && near(*pts.last().unwrap(), Pos2::new(32.0, 16.0)), "left to right");
        assert!(pts.iter().any(|p| (p.y - 0.0).abs() < 1e-3), "reaches the top");
    }

    #[test]
    fn a_polyline_is_cut_by_length() {
        let pts = [Pos2::new(0.0, 0.0), Pos2::new(10.0, 0.0), Pos2::new(10.0, 30.0)];
        assert_eq!(polyline_prefix(&pts, 0.0), vec![Pos2::ZERO]);
        assert_eq!(polyline_prefix(&pts, 0.125), vec![Pos2::ZERO, Pos2::new(5.0, 0.0)]);
        assert_eq!(polyline_prefix(&pts, 0.5), vec![Pos2::ZERO, Pos2::new(10.0, 0.0), Pos2::new(10.0, 10.0)]);
        assert_eq!(polyline_prefix(&pts, 1.0), pts.to_vec());
    }

    #[test]
    fn the_pipeline_highlight_travels_the_steps_and_back() {
        assert_eq!(pipeline_phase(0.0), 0.0);
        assert!((pipeline_phase(PIPELINE_CYCLE * 2.5) - 0.5).abs() < 1e-5);
        assert!((0.0..1.0).contains(&pipeline_phase(-0.3)));
        // On the first dot at the start, the last at the midpoint, the first again at the end.
        assert_eq!(steps_highlight(0.0), 0.0);
        assert_eq!(steps_highlight(0.5), 2.0);
        assert_eq!(steps_highlight(1.0), 0.0);
        // So the loop is seamless: one cycle ends where the next begins.
        assert_eq!(steps_highlight(0.0), steps_highlight(1.0));
        assert!((steps_highlight(0.25) - 1.0).abs() < 1e-5);
        assert!((steps_highlight(0.75) - 1.0).abs() < 1e-5);
        // Forward over the first half, back over the second.
        let at = |i: usize| steps_highlight(i as f32 / 32.0);
        assert!((0..16).all(|i| at(i + 1) >= at(i)));
        assert!((16..32).all(|i| at(i + 1) <= at(i)));
        assert!(at(4) > at(0) && at(28) < at(20));
        // Each dot in turn is the lit one.
        for i in 0..3 {
            assert_eq!(steps_glow(i as f32, i), 1.0);
            assert_eq!(steps_glow(i as f32, (i + 1) % 3), 0.0);
        }
    }
}
