//! Painting a [`Layout`]: the code blocks' backgrounds, the selection, each line's text with what
//! stands for its marker, a table's cells and lines, the fold arrows and the caret.

use std::ops::Range;
use std::sync::Arc;

use egui::emath::GuiRounding;
use egui::epaint::{StrokeKind, TextShape};
use egui::text::LayoutJob;
use egui::{Color32, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::project_notes::editor::model::{LineKind, Pos};
use crate::project_notes::editor::view::layout::Layout;
use crate::project_notes::editor::view::line::{LineView, baselines, glyph_rects};
use crate::project_notes::editor::view::sizes::*;
use crate::project_notes::editor::view::text::{ascent, font, format, look, measure};
use crate::ui::theme::Theme;

/// Which lines' fold arrows are drawn besides the folded ones', which always are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Arrows {
    /// The line under the pointer.
    pub hover: Option<usize>,
    /// Every line's, faintly: a touch screen has no hover.
    pub touch: bool,
}

/// Paint the layout: `origin` is where the column's top-left is on screen.
pub fn paint(p: &Painter, lay: &Layout, origin: Pos2, t: &Theme, selection: Option<(Pos, Pos)>, caret: Option<Pos>, arrows: Arrows) {
    let clip = p.clip_rect();
    let shown = |top: f32, h: f32| origin.y + top + h >= clip.top() - 2.0 && origin.y + top <= clip.bottom() + 2.0;
    let at = |r: Rect| r.translate(origin.to_vec2());
    for b in &lay.blocks {
        if shown(b.top(), b.height()) {
            p.rect_filled(at(*b), CODE_RADIUS * lay.zoom, Color32::from_black_alpha(CODE_ALPHA));
        }
    }
    let selected = selection.map_or_else(Vec::new, |(a, b)| lay.selection_rects(a, b));
    if !selected.is_empty() {
        for &r in &selected {
            if shown(r.top(), r.height()) {
                // The terminal's selection colour, so a selection looks the same in every pane.
                p.rect_filled(at(r), 0.0, t.selection);
            }
        }
    }
    // A galley, and its selected chars again, in the config's `selection-foreground`.
    let text = |pos: Pos2, g: &Arc<Galley>| {
        p.galley(pos, g.clone(), t.text);
        if let Some(color) = t.selection_text {
            let line = Rect::from_min_size(pos, g.size());
            for r in selected.iter().map(|&r| at(r)).filter(|r| r.intersects(line)) {
                let again = TextShape::new(pos, g.clone(), color).with_override_text_color(color);
                p.with_clip_rect(r.intersect(clip)).add(again);
            }
        }
    };
    for (i, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden && shown(v.top, v.reach())) {
        let line_at = origin + Vec2::new(v.x, v.top);
        let text_at = line_at + Vec2::new(0.0, v.seat.drop);
        paint_guides(p, v, origin, t);
        // The backgrounds of the inline code in `g`.
        let codes = |at: Pos2, g: &Galley, codes: &[Range<usize>]| {
            for rect in codes.iter().flat_map(|r| glyph_rects(g, r.start, r.end)) {
                let rect = rect.translate(at.to_vec2()).expand2(Vec2::new(INLINE_CODE_PAD, INLINE_CODE_PAD_Y) * v.zoom);
                p.rect_filled(rect, INLINE_CODE_RADIUS * v.zoom, Color32::from_white_alpha(INLINE_CODE_ALPHA));
            }
        };
        // The underlines of the links in `g`, just under their letters.
        let links = |at: Pos2, g: &Galley, links: &[Range<usize>]| {
            for (x0, x1, y) in links.iter().flat_map(|r| baselines(g, r.start, r.end)) {
                let top = y + LINK_UNDERLINE_GAP * v.zoom;
                let bar = Rect::from_min_max(Pos2::new(x0, top), Pos2::new(x1, top + LINK_UNDERLINE * v.zoom));
                p.rect_filled(bar.translate(at.to_vec2()), 0.0, t.accent);
            }
        };
        if let Some(g) = &v.galley {
            codes(text_at, g, &v.codes);
            links(text_at, g, &v.links);
        }
        if let Some(line) = &v.table {
            line.paint_lines(p, line_at, t, v.zoom);
            for (at, g) in &line.labels {
                p.galley(line_at + *at + Vec2::new(0.0, line.label_drop), g.clone(), t.text_dim);
            }
            for c in &line.cells {
                let at = line_at + c.at + Vec2::new(0.0, c.drop);
                codes(at, &c.galley, &c.codes);
                links(at, &c.galley, &c.links);
                text(at, &c.galley);
            }
        }
        let arrow = lay.fold_arrow(i).and_then(|r| {
            let folded = v.fold == Some(true);
            let color = if folded {
                Some(t.accent)
            } else if arrows.hover == Some(i) {
                Some(t.text_dim)
            } else {
                arrows.touch.then(|| t.text_dim.gamma_multiply(ARROW_TOUCH_ALPHA))
            };
            color.map(|c| (r, folded, c))
        });
        if let (Some(g), Some(left)) = (&v.lead, v.lead_left())
            && !(v.lead_yields && arrow.is_some())
        {
            // On the text's baseline, also when its font was scaled down.
            let own = g.job.sections[0].format.font_id.clone();
            let drop = ascent(p, font(&look(v.kind, t, v.zoom), false, false)) - ascent(p, own);
            text(origin + Vec2::new(left, v.top + v.seat.drop + drop), g);
        }
        if let Some(g) = &v.galley {
            text(text_at, g);
        }
        if !v.raw {
            paint_marker(p, v, origin, t, lay.width);
        }
        if let Some((r, folded, color)) = arrow {
            paint_arrow(p, at(r), folded, color);
        }
        if let (Some(r), Some(g)) = (lay.fold_dots(i), &v.dots) {
            p.galley(at(r).min + Vec2::new(0.0, v.seat.drop), g.clone(), t.text_dim);
        }
    }
    if let Some(c) = caret {
        let r = at(lay.caret_rect(c.line, c.col));
        p.rect_filled(Rect::from_min_max(Pos2::new(r.min.x - CARET_HALF, r.min.y), Pos2::new(r.min.x + CARET_HALF, r.max.y)), 0.0, t.accent);
    }
}

/// A fold arrow in `r`: a chevron pointing down, or right when its line is folded.
fn paint_arrow(p: &Painter, r: Rect, folded: bool, color: Color32) {
    let unit = r.width() / 24.0;
    let points = [(3.0, 8.0), (12.0, 17.0), (21.0, 8.0)].map(|(x, y): (f32, f32)| {
        let d = Vec2::new(x - 12.0, y - 12.0);
        // Folded: a quarter turn counterclockwise.
        let d = if folded { Vec2::new(d.y, -d.x) } else { d };
        r.center() + d * unit
    });
    p.add(egui::Shape::line(points.to_vec(), Stroke::new(ARROW_STROKE * unit, color)));
}

/// A nested list line's indent guides: for each ancestor level, a thin line at that level's
/// marker centre down the line's full height (consecutive lines join into one guide). None on
/// a raw line: its source starts at the column's edge, where the guides would cross it.
fn paint_guides(p: &Painter, v: &LineView, origin: Pos2, t: &Theme) {
    let color = t.text.gamma_multiply(GUIDE_ALPHA);
    let y = origin.y + v.top - v.space..=origin.y + v.top + v.height + v.space;
    for k in 0..v.level {
        let cx = origin.x + v.step * k as f32 + GUIDE_X * v.zoom;
        let half = GUIDE_WIDTH * v.zoom / 2.0;
        p.rect_filled(Rect::from_x_y_ranges(cx - half..=cx + half, y.clone()), 0.0, color);
    }
}

/// What stands where a rendered line's marker was: a dot, a number, a box, a bar, a rule.
/// `width` is the column's.
fn paint_marker(p: &Painter, v: &LineView, origin: Pos2, t: &Theme, width: f32) {
    let z = v.zoom;
    // Text is drawn from a whole pixel, so what is to be level with it starts from there too.
    let cy = (origin.y + v.top).round_to_pixels(p.pixels_per_point()) + v.seat.middle;
    let base = origin.x + v.step * v.level as f32;
    let body = || FontId::proportional(BODY_FONT * z);
    match v.kind {
        // The quote's bar stays beside a shown marker.
        LineKind::Quote => {
            let bar = Rect::from_min_size(Pos2::new(origin.x, origin.y + v.top), Vec2::new(QUOTE_BAR * z, v.height));
            p.rect_filled(bar, 0.0, t.accent);
        }
        _ if v.lead.is_some() => {}
        LineKind::Bullet { .. } => {
            let centre = Pos2::new(base + LIST_PAD * z + measure(p, body(), "-") / 2.0, cy);
            let radius = BULLET * BODY_FONT * z / 2.0;
            let folded = v.fold == Some(true);
            if folded {
                p.circle_filled(centre, radius + HALO * z, t.accent.gamma_multiply(HALO_ALPHA));
            }
            p.circle_filled(centre, radius, if folded { t.accent } else { t.text_dim });
        }
        LineKind::Ordered { n, .. } => {
            // In the text's row height, so it sits on the text's baseline.
            let l = look(v.kind, t, z);
            let g = p.layout_job(LayoutJob::single_section(format!("{n}."), format(&l, body(), t.text_dim, false)));
            p.galley(Pos2::new(base + LIST_PAD * z, origin.y + v.top + v.seat.drop), g, t.text_dim);
        }
        LineKind::Task { checked, .. } => {
            let Some(r) = v.checkbox() else { return };
            // Whole pixels, so its edges are sharp and rounding them doesn't move its middle.
            let ppp = p.pixels_per_point();
            let side = r.height().round_to_pixels(ppp);
            let min = Pos2::new(origin.x + r.left(), cy - side / 2.0);
            let r = Rect::from_min_size(min.round_to_pixels(ppp), Vec2::splat(side));
            let radius = CornerRadius::same((BOX_RADIUS * z).round() as u8);
            if checked {
                p.rect_filled(r, radius, t.accent);
                let c = r.center();
                let stroke = Stroke::new(CHECK_STROKE * z, t.card);
                p.line_segment([c + Vec2::new(-3.7, 0.2) * z, c + Vec2::new(-1.1, 3.2) * z], stroke);
                p.line_segment([c + Vec2::new(-1.1, 3.2) * z, c + Vec2::new(4.3, -3.2) * z], stroke);
            } else {
                p.rect_stroke(r, radius, Stroke::new(BOX_STROKE * z, t.text_dim), StrokeKind::Inside);
            }
        }
        LineKind::Rule => {
            let middle = Pos2::new(origin.x + width / 2.0, origin.y + v.top + v.pitch / 2.0);
            let line = Rect::from_center_size(middle, Vec2::new(width, RULE_WIDTH * z));
            p.rect_filled(line, 0.0, t.text_dim.gamma_multiply(RULE_ALPHA));
        }
        _ => {}
    }
}
