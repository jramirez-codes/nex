//! Painting primitives for the macOS / iOS-style chrome: the segmented tab track, glass
//! pills, pane cards (flat over a solid background, frosted glass over the wallpaper, with a
//! Liquid Glass edge over their content with `pane-glass`), bold UI font and text that fades
//! out instead of clipping.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::epaint::Shadow;
use egui::{Color32, CornerRadius, FontFamily, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use egui_glass::Material;

use crate::ui::backdrop::Backdrop;

pub const UI_BOLD: &str = "ui-bold";

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_BOLD.into()))
}

/// Only the top corners rounded (for glass highlights on the upper half of a shape).
pub(super) fn top_radius(r: u8) -> CornerRadius {
    CornerRadius { nw: r, ne: r, sw: 0, se: 0 }
}

/// The recessed track that holds the tabs (like an iOS segmented control). `bg` and `opacity`
/// are the config's `background` and `background-opacity` (see [`track_fill`]).
pub fn tab_track(p: &Painter, r: Rect, bg: Color32, opacity: f32) {
    p.rect_filled(r, 11, track_fill(Backdrop::get(p.ctx()), bg, opacity));
    p.rect_stroke(r, 11, Stroke::new(1.0_f32, Color32::from_white_alpha(12)), StrokeKind::Inside);
    // Inner shadow along the top edge sells the "recessed" look.
    p.line_segment(
        [Pos2::new(r.left() + 10.0, r.top() + 1.5), Pos2::new(r.right() - 10.0, r.top() + 1.5)],
        Stroke::new(1.0_f32, Color32::from_black_alpha(60)),
    );
}

/// A raised glass pill: Liquid Glass where [`egui_glass`] can draw it, else its flat fallback
/// (a translucent pill with a soft shadow, a hairline border and a highlight along the top
/// edge). The fallback gets clear glass: a tint would become its fill.
pub fn glass_pill(p: &Painter, r: Rect, radius: u8) {
    let mat = if egui_glass::is_active(p.ctx()) { pill_material(Backdrop::get(p.ctx())) } else { Material::REGULAR };
    egui_glass::paint(p, r, radius as f32, &mat);
}

/// The glass of [`glass_pill`]. Over a sharp wallpaper (no OS blur) the glass can't blur what
/// shows through it from behind the window, so it is darker, to keep the tab's or toast's
/// text readable over a busy wallpaper.
pub fn pill_material(backdrop: Backdrop) -> Material {
    if backdrop.wallpaper && !backdrop.blurred { Material::CONTROL.tinted(SHARP_PILL_TINT) } else { Material::CONTROL }
}

/// [`pill_material`]'s tint over a sharp wallpaper.
const SHARP_PILL_TINT: Color32 = Color32::from_black_alpha(200);

/// [`tab_track`]'s fill. Over the wallpaper, the tint a focused pane gets (see
/// [`pane_material`]), so the track reads as the panes' color, sharp wallpaper or blurred; on
/// a solid background a dark recess, as before.
pub fn track_fill(backdrop: Backdrop, bg: Color32, opacity: f32) -> Color32 {
    if backdrop.wallpaper { pane_material(bg, opacity, backdrop.blurred, 1.0).tint } else { Color32::from_black_alpha(70) }
}

/// The glass of a pane over the wallpaper. `bg` is the config's `background` color,
/// `opacity` its `background-opacity` (0..1), `blurred` whether the OS blurs the wallpaper,
/// `focus` 0 (unfocused) to 1 (focused; single panes count as focused).
pub fn pane_material(bg: Color32, opacity: f32, blurred: bool, focus: f32) -> Material {
    let focus = focus.clamp(0.0, 1.0);
    // Sharp wallpaper behind (no OS blur) needs a stronger tint to keep text readable.
    let base = if blurred { 0.35 + 0.40 * opacity } else { 0.60 + 0.38 * opacity };
    // Unfocused panes get a little more tint (what unfocused-split-opacity did).
    let a = (base + 0.10 * (1.0 - focus)).clamp(0.0, 0.98);
    Material {
        tint: Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), (a * 255.0).round() as u8),
        rim: Material::PANEL.rim * (0.7 + 0.5 * focus),
        ..Material::PANEL
    }
}

/// A pane over the wallpaper: a sheet of `mat` glass, outlined in `accent` if given (the
/// bell flash). It takes the place of [`card`].
pub fn pane_glass(p: &Painter, r: Rect, radius: u8, mat: &Material, accent: Option<Color32>) {
    egui_glass::panel(p, r, radius as f32, mat);
    if let Some(accent) = accent {
        p.rect_stroke(r, radius, Stroke::new(1.0_f32, accent), StrokeKind::Inside);
    }
}

/// The glass edge of a pane (`pane-glass`): [`Material::PANE_EDGE`], its rim brighter on a
/// focused pane. `focus` 0 to 1, as in [`pane_material`].
pub fn pane_edge_material(focus: f32) -> Material {
    let focus = focus.clamp(0.0, 1.0);
    Material { rim: Material::PANE_EDGE.rim * (0.7 + 0.5 * focus), ..Material::PANE_EDGE }
}

/// Paints a pane's glass edge over its content, once the content is drawn: the content at
/// the outline bends like a lens and the rim catches the light. Only with `pane-glass` over
/// the wallpaper ([`Backdrop::liquid`]) and real glass active; otherwise nothing.
pub fn pane_edge(p: &Painter, r: Rect, radius: u8, focus: f32) {
    if Backdrop::get(p.ctx()).liquid && egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, r, radius as f32, &pane_edge_material(focus));
    }
}

/// A pane card: drop shadow, translucent fill, hairline border and a faint glass edge on top.
/// `focus` (0 to 1) brightens the border and glass edge, so focus changes can fade.
pub fn card(p: &Painter, r: Rect, radius: u8, fill: Color32, focus: f32, accent: Option<Color32>) {
    card_shadow(p, r, radius);
    p.rect_filled(r, radius, fill);
    card_edge(p, r, radius, focus, accent);
}

/// A pane card's drop shadow (the first layer of [`card`]).
pub fn card_shadow(p: &Painter, r: Rect, radius: u8) {
    let shadow = Shadow { offset: [0, 3], blur: 16, spread: 0, color: Color32::from_black_alpha(70) };
    p.add(shadow.as_shape(r, radius));
}

/// A pane card's hairline border and glass edge (the last layer of [`card`]).
pub fn card_edge(p: &Painter, r: Rect, radius: u8, focus: f32, accent: Option<Color32>) {
    let alpha = |from: f32, to: f32| (from + (to - from) * focus.clamp(0.0, 1.0)).round() as u8;
    let border = accent.unwrap_or(Color32::from_white_alpha(alpha(20.0, 30.0)));
    p.rect_stroke(r, radius, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    let inset = radius as f32 + 2.0;
    // Skipped while a card is too narrow for it (mid split / close animation).
    if r.width() > inset * 2.0 {
        p.line_segment(
            [Pos2::new(r.left() + inset, r.top() + 1.5), Pos2::new(r.right() - inset, r.top() + 1.5)],
            Stroke::new(1.0_f32, Color32::from_white_alpha(alpha(10.0, 16.0))),
        );
    }
}

/// A one-line caption centered in `r` (under a sidebar icon). Too long to fit, it starts at
/// the left edge and fades out at the right, like [`faded_text`].
pub fn caption(p: &Painter, r: Rect, text: &str, font: FontId, color: Color32) {
    let galley = p.layout_no_wrap(text.to_owned(), font, color);
    let size = galley.size();
    let left = if size.x <= r.width() { r.center().x - size.x / 2.0 } else { r.left() };
    paint_faded(p, Pos2::new(left, r.center().y - size.y / 2.0), galley, color, r.width(), 14.0);
}

/// Draw single-line text vertically centered at `left_center`, fading the characters out over
/// the last `fade` points before `max_width` instead of hard-clipping them.
pub fn faded_text(p: &Painter, left_center: Pos2, text: &str, font: FontId, color: Color32, max_width: f32, fade: f32) {
    let galley = p.layout_no_wrap(text.to_owned(), font, color);
    let pos = left_center - Vec2::new(0.0, galley.size().y / 2.0);
    paint_faded(p, pos, galley, color, max_width, fade);
}

/// Paint a laid-out single-line galley with its top left at `pos`. If it is wider than
/// `max_width`, a copy is painted whose glyphs fade out by their vertex colors over the last
/// `fade` points; glyphs centered past the edge become fully transparent.
fn paint_faded(p: &Painter, pos: Pos2, galley: Arc<Galley>, color: Color32, max_width: f32, fade: f32) {
    if galley.size().x <= max_width {
        p.galley(pos, galley, color);
        return;
    }
    let cache = fade_cache(p.ctx());
    let pass = p.ctx().cumulative_pass_nr();
    let faded = cache.lock().unwrap_or_else(|e| e.into_inner()).get(galley, max_width, fade, pass);
    p.galley(pos, faded, color);
}

/// The context's [`FadeCache`].
fn fade_cache(ctx: &egui::Context) -> Arc<Mutex<FadeCache>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<FadeCache>>>(egui::Id::new("paint::faded_text")).clone())
}

/// What a faded galley depends on.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct FadeKey {
    /// The address of the laid-out galley. egui's galley cache returns the same one while the
    /// text, font and color stay and the fonts don't change.
    source: usize,
    /// The bits of the width.
    max_width: u32,
    /// The bits of the fade length.
    fade: u32,
}

/// Faded galleys kept across frames, so painting the same text again costs a lookup.
#[derive(Default)]
struct FadeCache {
    /// The source galley (kept so its address can't be reused), the faded galley and the pass
    /// number that last used it.
    entries: HashMap<FadeKey, (Arc<Galley>, Arc<Galley>, u64)>,
    /// The pass number of the latest lookup.
    pass: u64,
}

impl FadeCache {
    /// The faded copy of `source` for pass number `now`. The first lookup of a pass drops the
    /// entries that the previous pass didn't use, like egui's own galley cache.
    fn get(&mut self, source: Arc<Galley>, max_width: f32, fade: f32, now: u64) -> Arc<Galley> {
        if self.pass != now {
            self.entries.retain(|_, (_, _, last)| *last + 1 >= now);
            self.pass = now;
        }
        let key = FadeKey { source: Arc::as_ptr(&source) as usize, max_width: max_width.to_bits(), fade: fade.to_bits() };
        let (_, faded, last) = self.entries.entry(key).or_insert_with(|| {
            let faded = Arc::new(fade_galley(&source, max_width, fade));
            (source, faded, now)
        });
        *last = now;
        faded.clone()
    }
}

/// A copy of `galley` with each glyph's alpha set by where the center of its advance falls.
fn fade_galley(galley: &Galley, max_width: f32, fade: f32) -> Galley {
    let mut faded = galley.clone();
    for placed in &mut faded.rows {
        let row_x = placed.pos.x;
        let row = Arc::make_mut(&mut placed.row);
        let range = row.visuals.glyph_vertex_range.clone();
        // Each glyph with ink has four consecutive vertices, in glyph order.
        let inked = row.glyphs.iter().filter(|g| !g.uv_rect.is_nothing());
        for (g, quad) in inked.zip(row.visuals.mesh.vertices[range].chunks_exact_mut(4)) {
            let center = row_x + g.pos.x + g.advance_width / 2.0;
            let alpha = ((max_width - center) / fade).clamp(0.0, 1.0);
            for v in quad {
                v.color = v.color.gamma_multiply(alpha * alpha);
            }
        }
    }
    faded
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use egui::text::{LayoutJob, TextFormat};
    use egui::{Context, LayerId, Shape};

    use super::*;

    const LONG: &str = "a rather long tab title that cannot possibly fit";

    /// Run `paint` in a headless frame and return the galleys of the shapes it painted.
    fn painted(paint: impl Fn(&Painter)) -> Vec<Arc<Galley>> {
        let ctx = Context::default();
        let mut galleys = Vec::new();
        let _ = ctx.run(Default::default(), |ctx| {
            let layer = LayerId::background();
            paint(&ctx.layer_painter(layer));
            let shapes: Vec<_> = ctx.graphics_mut(|g| std::mem::take(g.entry(layer))).all_entries().cloned().collect();
            galleys = shapes
                .into_iter()
                .map(|s| match s.shape {
                    Shape::Text(text) => text.galley,
                    other => panic!("not a text shape: {other:?}"),
                })
                .collect();
        });
        galleys
    }

    fn paint_one(text: &str, max_width: f32, fade: f32) -> Arc<Galley> {
        let mut galleys = painted(|p| faded_text(p, Pos2::new(0.0, 10.0), text, FontId::proportional(13.0), Color32::WHITE, max_width, fade));
        assert_eq!(galleys.len(), 1);
        galleys.remove(0)
    }

    /// The center x and alpha of every glyph quad, left to right.
    fn quads(galley: &Galley) -> Vec<(f32, u8)> {
        let mut out = Vec::new();
        for placed in &galley.rows {
            let visuals = &placed.row.visuals;
            for quad in visuals.mesh.vertices[visuals.glyph_vertex_range.clone()].chunks_exact(4) {
                assert!(quad.iter().all(|v| v.color == quad[0].color));
                let min = quad.iter().map(|v| v.pos.x).fold(f32::INFINITY, f32::min);
                let max = quad.iter().map(|v| v.pos.x).fold(f32::NEG_INFINITY, f32::max);
                out.push((placed.pos.x + (min + max) / 2.0, quad[0].color.a()));
            }
        }
        out
    }

    #[test]
    fn the_track_is_the_focused_panes_color_over_the_wallpaper() {
        let bg = Color32::from_rgb(0x1f, 0x1b, 0x1e);
        for blurred in [false, true] {
            let backdrop = Backdrop { wallpaper: true, blurred, translucent: true, liquid: false };
            assert_eq!(track_fill(backdrop, bg, 0.9), pane_material(bg, 0.9, blurred, 1.0).tint);
        }
        assert_eq!(track_fill(Backdrop::default(), bg, 0.9), Color32::from_black_alpha(70));
    }

    #[test]
    fn pills_darken_over_a_sharp_wallpaper() {
        let sharp = Backdrop { wallpaper: true, blurred: false, translucent: true, liquid: false };
        let blurred = Backdrop { blurred: true, ..sharp };
        assert!(pill_material(sharp).tint.a() > pill_material(blurred).tint.a());
        assert_eq!(pill_material(blurred), Material::CONTROL);
        assert_eq!(pill_material(Backdrop::default()), Material::CONTROL);
    }

    #[test]
    fn pane_glass_is_tinted_for_readability_and_focus() {
        let bg = Color32::from_rgb(30, 20, 40);
        let mat = |opacity, blurred, focus| pane_material(bg, opacity, blurred, focus);
        let alpha = |m: Material| m.tint.a();
        assert!(alpha(mat(0.8, false, 1.0)) > alpha(mat(0.8, true, 1.0)));
        assert!(alpha(mat(0.8, true, 0.0)) > alpha(mat(0.8, true, 1.0)));
        assert!(alpha(mat(0.9, true, 1.0)) > alpha(mat(0.5, true, 1.0)));
        let tint = mat(1.0, true, 1.0).tint;
        let want = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), tint.a());
        assert_eq!(tint, want);
        assert!(mat(0.8, true, 1.0).rim > mat(0.8, true, 0.0).rim);
    }

    #[test]
    fn the_pane_edge_is_brighter_when_focused() {
        let (unfocused, focused) = (pane_edge_material(0.0), pane_edge_material(1.0));
        assert!(focused.rim > unfocused.rim);
        for m in [unfocused, focused] {
            assert!(m.edge_only);
            assert_eq!(m.tint, Color32::TRANSPARENT);
        }
        assert_eq!(pane_edge_material(2.0), focused);
        assert_eq!(pane_edge_material(-1.0), unfocused);
    }

    /// The shapes [`pane_edge`] adds on a context with no renderer, so glass isn't active.
    fn pane_edge_shapes(liquid: bool) -> usize {
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(200.0, 100.0));
        let output = ctx.run(Default::default(), |ctx| {
            Backdrop { wallpaper: true, blurred: false, translucent: true, liquid }.set(ctx);
            pane_edge(&ctx.layer_painter(LayerId::background()), rect, 12, 1.0);
        });
        output.shapes.len()
    }

    #[test]
    fn no_pane_edge_without_real_glass() {
        assert_eq!(pane_edge_shapes(true), 0);
    }

    #[test]
    fn no_pane_edge_without_liquid() {
        assert_eq!(pane_edge_shapes(false), 0);
    }

    #[test]
    fn short_text_is_drawn_as_is() {
        let galley = paint_one("short", 500.0, 20.0);
        let vertices: Vec<_> = galley.rows.iter().flat_map(|r| &r.row.visuals.mesh.vertices).collect();
        assert!(!vertices.is_empty());
        assert!(vertices.iter().all(|v| v.color == Color32::WHITE));
    }

    #[test]
    fn long_text_fades_toward_the_edge() {
        let quads = quads(&paint_one(LONG, 60.0, 20.0));
        assert!(quads.windows(2).all(|w| w[0].1 >= w[1].1), "{quads:?}");
        assert_eq!(quads[0].1, 255);
        assert!(quads.iter().any(|q| q.0 > 60.0));
        assert!(quads.iter().filter(|q| q.0 > 60.0).all(|q| q.1 == 0), "{quads:?}");
        assert!(quads.iter().any(|q| q.1 > 0 && q.1 < 255), "{quads:?}");
    }

    #[test]
    fn fade_matches_the_old_per_glyph_curve() {
        let (max_width, fade) = (120.0, 40.0);
        let galley = paint_one(LONG, max_width, fade);
        // Whitespace has no quad, so pair the quads with the glyphs that have one.
        let glyphs = galley.rows[0].row.glyphs.iter().filter(|g| !g.uv_rect.is_nothing());
        let quads = quads(&galley);
        assert_eq!(quads.len(), glyphs.clone().count());
        for (g, (_, got)) in glyphs.zip(quads) {
            let alpha = ((max_width - (g.pos.x + g.advance_width / 2.0)) / fade).clamp(0.0, 1.0);
            let want = Color32::WHITE.gamma_multiply(alpha * alpha).a();
            assert!(got.abs_diff(want) <= 1, "{:?}: got {got}, want {want}", g.chr);
        }
    }

    /// Run one pass of `ctx` that paints `text`, faded, and return the painted galley.
    fn paint_pass(ctx: &Context, text: &str) -> Arc<Galley> {
        let mut galley = None;
        let _ = ctx.run(Default::default(), |ctx| {
            let layer = LayerId::background();
            faded_text(&ctx.layer_painter(layer), Pos2::ZERO, text, FontId::proportional(13.0), Color32::WHITE, 60.0, 20.0);
            galley = ctx.graphics_mut(|g| std::mem::take(g.entry(layer))).all_entries().find_map(|s| match &s.shape {
                Shape::Text(text) => Some(text.galley.clone()),
                _ => None,
            });
        });
        galley.expect("a text shape")
    }

    #[test]
    fn faded_galley_is_reused_across_frames() {
        let ctx = Context::default();
        let first = paint_pass(&ctx, LONG);
        let second = paint_pass(&ctx, LONG);
        assert!(Arc::ptr_eq(&first, &second));
    }

    #[test]
    fn fade_cache_forgets_unused_text() {
        let ctx = Context::default();
        paint_pass(&ctx, LONG);
        paint_pass(&ctx, "another title that is also too long to fit");
        let b = paint_pass(&ctx, "another title that is also too long to fit");
        let cache = fade_cache(&ctx);
        let cache = cache.lock().unwrap();
        assert_eq!(cache.entries.len(), 1);
        assert!(cache.entries.values().all(|(_, faded, _)| Arc::ptr_eq(faded, &b)));
    }

    /// `faded_text` as it was: a second layout job with one section per glyph.
    fn faded_text_old(p: &Painter, left_center: Pos2, text: &str, font: FontId, color: Color32, max_width: f32, fade: f32) {
        let galley = p.layout_no_wrap(text.to_owned(), font.clone(), color);
        let h = galley.size().y;
        let pos = left_center - Vec2::new(0.0, h / 2.0);
        if galley.size().x <= max_width {
            p.galley(pos, galley, color);
            return;
        }
        let mut job = LayoutJob::default();
        if let Some(row) = galley.rows.first() {
            for g in &row.row.glyphs {
                let center = g.pos.x + g.advance_width / 2.0;
                if center > max_width {
                    break;
                }
                let alpha = ((max_width - center) / fade).clamp(0.0, 1.0);
                job.append(
                    &g.chr.to_string(),
                    0.0,
                    TextFormat { font_id: font.clone(), color: color.gamma_multiply(alpha * alpha), ..Default::default() },
                );
            }
        }
        let faded = p.layout_job(job);
        p.galley(pos, faded, color);
    }

    /// Times a faded label, old against new: the same width every call, and a width that
    /// changes every call.
    /// Run with `cargo test --release -p nex faded_text_measure -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn faded_text_measure() {
        const PASSES: u32 = 200;
        const CALLS: u32 = 50;
        let title = "nex — ~/Documents/projects/terminal: cargo test --workspace";
        let title = format!("{title:<60.60}");
        let same: fn(u32) -> f32 = |_| 120.0;
        let changing: fn(u32) -> f32 = |i| 120.0 + (i % 64) as f32 * 0.5;
        for (case, width) in [("same width", same), ("changing width", changing)] {
            for (name, paint) in [("old", faded_text_old as fn(&_, _, &_, _, _, _, _)), ("new", faded_text)] {
                let ctx = Context::default();
                let mut spent = Duration::ZERO;
                // The first pass warms up the fonts and is not timed.
                for pass in 0..=PASSES {
                    let _ = ctx.run(Default::default(), |ctx| {
                        let p = ctx.layer_painter(LayerId::background());
                        let start = Instant::now();
                        for i in 0..CALLS {
                            paint(&p, Pos2::ZERO, &title, FontId::proportional(13.0), Color32::WHITE, width(pass * CALLS + i), 20.0);
                        }
                        if pass > 0 {
                            spent += start.elapsed();
                        }
                    });
                }
                println!("{case}, {name}: {:.2} µs per call", spent.as_secs_f64() * 1e6 / f64::from(PASSES * CALLS));
            }
        }
    }
}
