//! Glossy per-process app tiles (tab icons, the pane-icon deck and the Agents pane's
//! avatars), and the glyphs drawn on them and in pane headers.

use egui::epaint::{PathShape, Shadow};
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::ui::icons::file_icons::paint_glyph;
#[cfg(doc)]
use crate::ui::icons::process::title_mark;
use crate::ui::icons::process::{AGENTS_PROCESS, DIFF_PROCESS, Kind, NOTE_PROCESS, PIPELINE_PROCESS, initial, kind};
use crate::ui::icons::{icon_file, icon_folder};
use crate::ui::motion::glide::smoothstep;
use crate::ui::surfaces::paint::{bold, top_radius};

/// The Git logo (Devicons' "git"), for Changes panes.
const GIT_LOGO: char = '\u{e702}';

/// Base color for a process' tile.
pub fn tile_color(process: &str) -> Color32 {
    match process {
        "node" | "nodejs" | "npm" | "npx" | "pnpm" | "yarn" => Color32::from_rgb(0x3c, 0x87, 0x3a),
        "deno" => Color32::from_rgb(0x30, 0x30, 0x34),
        "bun" => Color32::from_rgb(0xf4, 0xe6, 0xc9),
        "python" | "python3" | "ipython" => Color32::from_rgb(0x35, 0x72, 0xa5),
        "nvim" | "vim" | "vi" => Color32::from_rgb(0x4e, 0x9a, 0x3e),
        "git" | "lazygit" | "tig" | "gitui" | DIFF_PROCESS => Color32::from_rgb(0xe8, 0x4e, 0x31),
        "claude" => Color32::from_rgb(0xd9, 0x77, 0x57),
        "codex" => Color32::from_rgb(0xf2, 0xf2, 0xf2),
        "opencode" => Color32::from_rgb(0x2b, 0x5c, 0x8a),
        AGENTS_PROCESS => Color32::from_rgb(0x5e, 0x5c, 0xe6),
        NOTE_PROCESS => Color32::from_rgb(0x6b, 0x6b, 0x72),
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

pub(crate) fn is_light(c: Color32) -> bool {
    (c.r() as u32 * 299 + c.g() as u32 * 587 + c.b() as u32 * 114) / 1000 > 170
}

/// A glossy, iOS-style app tile representing the process running in a tab.
///
/// `r` may be narrower than it is tall (a card mid-flip); the glyph then shrinks and fades
/// with the squash instead of spilling past the tile's edges.
/// `mark` (see [`title_mark`]) replaces the tile's own glyph. `phase` (see [`pipeline_phase`])
/// is where a running pipeline's glyph is in its cycle; `None` draws it at rest.
pub fn app_tile(p: &Painter, r: Rect, process: &str, mark: Option<&str>, phase: Option<f32>) {
    let radius = tile_radius(r);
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
    let upper = Rect::from_min_max(r.min, Pos2::new(r.right(), r.center().y));
    p.rect_filled(upper, top_radius(radius), Color32::from_white_alpha(if is_light(base) { 40 } else { 22 }));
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
    // An agent whose title has no mark (asleep, or not titled yet) shows its CLI's mark at
    // rest: Claude's ✳, not the letter C.
    if let Some(mark) = mark.filter(|m| !m.trim().is_empty()).or_else(|| resting_mark(process)) {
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
        Kind::Note => icon_file(&p, Rect::from_center_size(r.center(), Vec2::splat(r.height() * 0.56)), fg),
        Kind::Pipeline => blocks(&p, r, fg, phase),
        Kind::Other => {
            p.text(r.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, initial(process), bold(r.height() * 0.58), fg);
        }
    }
}

/// The mark an agent CLI's title shows at rest, standing in as its glyph when its title has
/// none.
fn resting_mark(process: &str) -> Option<&'static str> {
    (process == "claude").then_some(nex_host::clis::claude::IDLE_MARK)
}

/// How round a tile `r`'s corners are: a quarter of its side, as an iOS app icon's.
pub fn tile_radius(r: Rect) -> u8 {
    (r.width().min(r.height()) * 0.26) as u8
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
        Kind::Note => icon_file(p, r, color),
        Kind::Pipeline => blocks(p, r.expand(r.width() * 0.15), color, None),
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

/// How long a running pipeline's highlight takes to travel its glyph's nine blocks.
pub const PIPELINE_CYCLE: f64 = 2.7;

/// Where a running pipeline's glyph is in its cycle at `time` (seconds): 0 to 1.
pub fn pipeline_phase(time: f64) -> f32 {
    (time / PIPELINE_CYCLE).rem_euclid(1.0) as f32
}

/// The order the running highlight visits a pipeline glyph's cells (row-major, 0 top left):
/// along the top row, back along the middle, along the bottom.
const SNAKE: [usize; 9] = [0, 1, 2, 5, 4, 3, 6, 7, 8];

/// How many cells behind the highlight its trail fades out over.
const TRAIL: f32 = 3.0;

/// How lit a cell's block is at rest (no phase), and while running when the highlight is
/// nowhere near it.
const BLOCK_REST: f32 = 0.55;
const BLOCK_IDLE: f32 = 0.28;

/// Where the highlight is along [`SNAKE`] at `phase`: 0 on its first cell, rising evenly to
/// just under 9; phase 1 wraps to 0.
fn snake_head(phase: f32) -> f32 {
    phase.rem_euclid(1.0) * SNAKE.len() as f32
}

/// How lit the block at step `k` of [`SNAKE`] is (0 to 1) with the highlight at `head`:
/// 1 under it, fading to 0 over [`TRAIL`] cells behind it, and easing in over the last cell
/// before the highlight reaches it. Distances wrap, so the trail of the last cells carries
/// over into the next cycle.
fn snake_glow(head: f32, k: usize) -> f32 {
    let n = SNAKE.len() as f32;
    let d = (head - k as f32).rem_euclid(n); // how far the head has gone past step k
    if d > n - 1.0 { smoothstep(d - (n - 1.0)) } else { (1.0 - d / TRAIL).max(0.0) }
}

/// How much the block at step `k` swells (0 to 1): only the highlight's own cell, easing
/// across one cell either way.
fn snake_swell(head: f32, k: usize) -> f32 {
    let n = SNAKE.len() as f32;
    let d = (head - k as f32).rem_euclid(n);
    smoothstep(1.0 - d.min(n - d))
}

/// A pipeline: nine rounded blocks in a 3x3 grid. At rest they are all evenly dim. With a
/// `phase` (it's running), a highlight travels them in a snake ([`SNAKE`]): the block under
/// it is fully bright and a little larger, and those it passed fade behind it.
fn blocks(p: &Painter, r: Rect, color: Color32, phase: Option<f32>) {
    let s = r.width().min(r.height());
    let small = s < 24.0;
    let side = s * 0.62;
    let mut gap = (side * 0.1).max(1.0);
    let mut block = ((side - 2.0 * gap) / 3.0).max(2.0);
    if small {
        gap = gap.round().max(1.0);
        block = block.floor().max(2.0);
    }
    let grid = 3.0 * block + 2.0 * gap;
    let mut origin = r.center() - Vec2::splat(grid / 2.0);
    if small {
        origin.x = origin.x.round();
        origin.y = origin.y.round();
    }
    let radius = if small { 0.0 } else { block * 0.28 };
    let head = phase.map(snake_head);
    for (k, &cell) in SNAKE.iter().enumerate() {
        let (row, col) = (cell / 3, cell % 3);
        let c = origin + Vec2::new(col as f32 * (block + gap) + block / 2.0, row as f32 * (block + gap) + block / 2.0);
        let (alpha, size) = match head {
            None => (BLOCK_REST, block),
            Some(h) => {
                let glow = if small { snake_swell(h, k) } else { snake_glow(h, k) };
                (BLOCK_IDLE + (1.0 - BLOCK_IDLE) * glow, block * (1.0 + 0.15 * snake_swell(h, k)))
            }
        };
        p.rect_filled(Rect::from_center_size(c, Vec2::splat(size)), radius, color.gamma_multiply(alpha));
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
    fn a_tile_is_a_rounded_square_within_its_rect() {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let r = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::splat(32.0));
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            app_tile(&p, r, "claude", None, None);
        });
        assert!(!out.shapes.is_empty());
        let mut rects = Vec::new();
        for s in &out.shapes {
            collect_rects(&s.shape, &mut rects);
        }
        assert!(!rects.is_empty());
        for (rect, radius) in rects {
            assert!(rect.width() <= r.width() + 0.01, "{rect:?} wider than the avatar");
            assert!(radius <= tile_radius(r), "{rect:?} has corners {radius}: a rounded square's, not a circle's");
        }
    }

    fn collect_rects(s: &Shape, out: &mut Vec<(Rect, u8)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| collect_rects(s, out)),
            Shape::Rect(r) => out.push((r.rect, r.corner_radius.nw)),
            _ => {}
        }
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
    fn the_pipeline_snake_visits_the_cells_in_order() {
        assert_eq!(SNAKE, [0, 1, 2, 5, 4, 3, 6, 7, 8]);
        for k in 0..9 {
            let head = snake_head(k as f32 / 9.0);
            assert!((head - k as f32).abs() < 1e-4);
            assert!((snake_glow(head, k) - 1.0).abs() < 1e-5);
            assert_eq!(snake_swell(head, k), 1.0);
            for j in (0..9).filter(|&j| j != k) {
                assert_eq!(snake_swell(head, j), 0.0, "step {j} with the head on {k}");
            }
        }
    }

    #[test]
    fn phase_zero_lights_the_first_cell() {
        assert_eq!(snake_head(0.0), 0.0);
        assert_eq!(snake_glow(0.0, 0), 1.0);
        for k in 1..=5 {
            assert_eq!(snake_glow(0.0, k), 0.0, "step {k} is ahead of the head");
        }
    }

    #[test]
    fn the_pipeline_phase_wraps() {
        assert_eq!(pipeline_phase(0.0), 0.0);
        assert!((pipeline_phase(PIPELINE_CYCLE * 2.5) - 0.5).abs() < 1e-5);
        assert!((0.0..1.0).contains(&pipeline_phase(-0.3)));
        assert_eq!(snake_head(1.0), snake_head(0.0));
        // The head eases into the first cell as the cycle closes.
        assert!(snake_glow(8.999, 0) > 0.99);
        // And the trail of the last cells carries over.
        let g = snake_glow(0.5, 8);
        assert!(g > 0.0 && g < 1.0, "{g}");
    }

    #[test]
    fn the_trail_fades_monotonically() {
        let g = |k| snake_glow(8.0, k);
        assert!(g(8) > g(7) && g(7) > g(6) && g(6) > g(5));
        assert_eq!(g(5), 0.0);
        let mut prev = f32::MAX;
        for i in 0..64 {
            let now = snake_glow(4.0 + i as f32 / 64.0, 4);
            assert!(now <= prev, "step 4 brightened at sample {i}");
            prev = now;
        }
    }

    #[test]
    fn the_pipeline_tile_draws_nine_blocks() {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let _ = ctx.run(egui::RawInput::default(), |_| {});
        for size in [16.0, 48.0] {
            let r = Rect::from_min_size(Pos2::new(20.0, 20.0), Vec2::splat(size));
            for phase in [None, Some(3.0 / 9.0)] {
                let out = ctx.run(egui::RawInput::default(), |ctx| {
                    let p = ctx.layer_painter(egui::LayerId::background());
                    app_tile(&p, r, PIPELINE_PROCESS, None, phase);
                });
                let mut rects = Vec::new();
                for s in &out.shapes {
                    collect_rects(&s.shape, &mut rects);
                }
                let blocks: Vec<Rect> = rects.into_iter().map(|(rect, _)| rect).filter(|rect| rect.width() < r.width() / 2.0).collect();
                let what = format!("size {size}, phase {phase:?}");
                assert_eq!(blocks.len(), 9, "{what}");
                for (i, a) in blocks.iter().enumerate() {
                    assert!(r.contains_rect(*a), "{what}: {a:?} outside {r:?}");
                    for b in &blocks[i + 1..] {
                        assert!(!a.shrink(0.01).intersects(b.shrink(0.01)), "{what}: {a:?} overlaps {b:?}");
                    }
                }
                let base = blocks.iter().map(|b| b.width()).fold(f32::MAX, f32::min);
                let larger = blocks.iter().filter(|b| b.width() > base + 0.01).count();
                assert_eq!(larger, usize::from(phase.is_some()), "{what}");
            }
        }
    }
}
