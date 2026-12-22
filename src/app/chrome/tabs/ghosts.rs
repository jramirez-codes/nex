//! Closed tabs folding into their ×.

use egui::emath::TSTransform;
use egui::{FontId, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, Vec2};

use crate::app::App;
use crate::app::animation::tab_close::GLYPH;
use crate::ui::theme::Theme;
use crate::ui::{icons, motion::glide, surfaces::paint};

use super::{TAB_END_PAD, TAB_HOVER, TAB_ROUNDING, TAB_SEPARATOR, TITLE_FADE, TITLE_SIZE};

impl App {
    /// Start closed tabs' animations on their first frame and drop finished ones.
    pub(in crate::app::chrome) fn advance_tab_ghosts(&mut self, ctx: &egui::Context, now: f64) {
        if !glide::animations(ctx) {
            self.chrome.strip.tab_ghosts.clear();
            return;
        }
        for g in &mut self.chrome.strip.tab_ghosts {
            g.start.get_or_insert(now);
        }
        self.chrome.strip.tab_ghosts.retain(|g| !g.done(now));
        if !self.chrome.strip.tab_ghosts.is_empty() {
            ctx.request_repaint();
        }
    }

    /// Closed tabs going into their ×. A background tab (tint, icon and title) is painted as
    /// it was and then scaled, as one piece, toward the × center; the active tab's title and
    /// icon fade under the folding pill (painted already). The × itself goes last.
    pub(in crate::app::chrome) fn paint_tab_ghosts(&self, ui: &Ui, now: f64, theme: &Theme) {
        let painter = ui.painter();
        for g in &self.chrome.strip.tab_ghosts {
            let (f, d) = (g.frame(now), &g.drawn);
            if f.scale > 0.0 && (f.content > 0.0 || f.tint > 0.0) {
                let start = painter.add(Shape::Noop);
                if f.tint > 0.0 {
                    let fill = TAB_HOVER.gamma_multiply(f.tint);
                    painter.rect_filled(d.rect.shrink(1.0), TAB_ROUNDING, fill);
                    painter.rect_stroke(
                        d.rect.shrink(1.0),
                        TAB_ROUNDING,
                        Stroke::new(1.0_f32, TAB_SEPARATOR.gamma_multiply(f.tint * 0.6)),
                        StrokeKind::Inside,
                    );
                }
                if f.content > 0.0 {
                    let mut p = painter.clone();
                    p.multiply_opacity(f.content);
                    icons::app_tile(&p, d.icon, &g.process, g.mark.as_deref(), None);
                    let color = if d.active { theme.text_bright } else { theme.text_dim };
                    let right = if self.chrome.strip.scroll.on { d.rect.right() - TAB_END_PAD } else { d.close.left() - 2.0 };
                    let width = right - d.text_left;
                    paint::faded_text(
                        &p,
                        Pos2::new(d.text_left, d.rect.center().y),
                        &g.title,
                        FontId::proportional(TITLE_SIZE),
                        color,
                        width,
                        TITLE_FADE,
                    );
                }
                let end = painter.add(Shape::Noop);
                if f.scale < 1.0 {
                    // Scale about the × center: x' = s·x + (1 − s)·pivot.
                    let shrink = TSTransform::new(g.pivot().to_vec2() * (1.0 - f.scale), f.scale);
                    ui.ctx().graphics_mut(|l| l.entry(painter.layer_id()).transform_range(start, end, shrink));
                }
            }
            if f.glyph > 0.0 {
                let r = Rect::from_center_size(g.pivot(), Vec2::splat(GLYPH * f.glyph_scale));
                icons::icon_close(painter, r, theme.text_bright.gamma_multiply(f.glyph));
            }
        }
    }
}
