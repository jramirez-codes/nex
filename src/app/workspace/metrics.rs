//! Font sizes (per-pane zoom) and the terminal cell geometry they produce.

use egui::{FontFamily, FontId, Pos2, Rect};

use crate::config::{FONT_MAX, FONT_MIN};
use crate::pane::PaneId;
use crate::render::{CellMetrics, FONT_REGULAR};
use crate::terminal::GridSize;

use crate::app::App;

impl App {
    /// The terminal content rect inside a pane card (below the header, inside the padding).
    pub(in crate::app) fn term_rect_for(&self, card: Rect, ppp: f32) -> Rect {
        let pad = self.cfg.window_padding;
        let top = if self.cfg.pane_headers { card.top() + self.header_height() } else { card.top() + pad * 0.5 };
        let r = Rect::from_min_max(Pos2::new(card.left() + pad, top + 2.0), Pos2::new(card.right() - pad, card.bottom() - pad * 0.6));
        // Snap the origin to the pixel grid so glyphs stay crisp.
        Rect::from_min_size(Pos2::new((r.left() * ppp).round() / ppp, (r.top() * ppp).round() / ppp), r.size())
    }

    pub(in crate::app) fn grid_for(&self, card: Rect, ppp: f32, m: CellMetrics) -> GridSize {
        if !card.is_positive() {
            return GridSize { cols: 80, lines: 24 };
        }
        let r = self.term_rect_for(card, ppp);
        GridSize { cols: ((r.width() / m.width).floor() as usize).max(2), lines: ((r.height() / m.height).floor() as usize).max(1) }
    }

    /// Font size of one pane (its own zoom level, or the config default).
    pub(in crate::app) fn pane_font(&self, id: PaneId) -> f32 {
        self.pane_fonts.get(&id).copied().unwrap_or(self.cfg.font_size)
    }

    /// The size pane `id` is drawn at: its own size, scaled up while it is zoomed.
    pub(in crate::app) fn render_font(&self, id: PaneId) -> f32 {
        match self.input.zoom_font {
            Some((z, size)) if z == id => size,
            _ => self.pane_font(id),
        }
    }

    /// Set the zoomed pane's font: its own size scaled by `scale` (in half points, so resizing
    /// the window doesn't build a glyph atlas per frame), or `None` when nothing is zoomed.
    pub(in crate::app) fn set_zoom_font(&mut self, ctx: &egui::Context, zoom: Option<(PaneId, f32)>) {
        self.input.zoom_font = zoom.map(|(id, scale)| (id, ((self.pane_font(id) * scale * 2.0).round() / 2.0).clamp(FONT_MIN, FONT_MAX)));
        if let Some((_, size)) = self.input.zoom_font
            && !self.frame.metrics.contains_key(&size.to_bits())
        {
            let m = self.compute_metrics(ctx, size);
            self.frame.metrics.insert(size.to_bits(), m);
        }
    }

    /// Zoom only pane `id`; `None` resets it to the config size.
    pub(in crate::app) fn set_pane_font(&mut self, ctx: &egui::Context, id: PaneId, size: Option<f32>) {
        match size.map(|s| s.clamp(FONT_MIN, FONT_MAX)) {
            Some(s) if s != self.cfg.font_size => {
                self.pane_fonts.insert(id, s);
            }
            _ => {
                self.pane_fonts.remove(&id);
            }
        }
        self.update_metrics(ctx);
    }

    pub(in crate::app) fn compute_metrics(&self, ctx: &egui::Context, font_size: f32) -> CellMetrics {
        let fid = FontId::new(font_size, FontFamily::Name(FONT_REGULAR.into()));
        let (w, h) = ctx.fonts_mut(|f| (f.glyph_width(&fid, 'M'), f.row_height(&fid)));
        let ppp = ctx.pixels_per_point();
        let height = (h * (1.0 + self.cfg.cell_height_adjust) * ppp).round() / ppp;
        let width = ((w * ppp).round().max(1.0)) / ppp;
        CellMetrics { width, height, baseline_offset: (((height - h) / 2.0) * ppp).round() / ppp, font_size, ppp }
    }

    /// Metrics for `font_size`, from this frame's cache when available.
    pub(in crate::app) fn metrics_for(&self, ctx: &egui::Context, font_size: f32) -> CellMetrics {
        match self.frame.metrics.get(&font_size.to_bits()) {
            Some(m) => *m,
            None => self.compute_metrics(ctx, font_size),
        }
    }

    /// Cell metrics of pane `id` (filled by `update_metrics` each frame).
    pub(in crate::app) fn pane_metrics(&self, id: PaneId) -> CellMetrics {
        let size = self.render_font(id);
        self.frame.metrics.get(&size.to_bits()).or_else(|| self.frame.metrics.get(&self.cfg.font_size.to_bits())).copied().unwrap_or(CellMetrics {
            width: 8.0,
            height: 17.0,
            baseline_offset: 0.0,
            font_size: size,
            ppp: 1.0,
        })
    }

    /// Metrics for the default size and every per-pane size in use. Called every frame, but
    /// the map is rebuilt only when its `MetricsKey` changes: the scale, a size in use, the
    /// cell height adjustment, or the base font's measured cell (new fonts).
    pub(in crate::app) fn update_metrics(&mut self, ctx: &egui::Context) {
        let mut sizes: Vec<u32> = self.pane_fonts.values().map(|s| s.to_bits()).collect();
        sizes.push(self.cfg.font_size.to_bits());
        sizes.extend(self.input.zoom_font.map(|(_, s)| s.to_bits()));
        sizes.sort_unstable();
        sizes.dedup();
        let fid = FontId::new(self.cfg.font_size, FontFamily::Name(FONT_REGULAR.into()));
        let (w, h) = ctx.fonts_mut(|f| (f.glyph_width(&fid, 'M'), f.row_height(&fid)));
        let key = MetricsKey {
            ppp: ctx.pixels_per_point().to_bits(),
            sizes,
            cell_height_adjust: self.cfg.cell_height_adjust.to_bits(),
            base_cell: (w.to_bits(), h.to_bits()),
        };
        if self.frame.metrics_key.as_ref() == Some(&key) {
            return;
        }
        self.frame.metrics.clear();
        for &bits in &key.sizes {
            let m = self.compute_metrics(ctx, f32::from_bits(bits));
            self.frame.metrics.insert(bits, m);
        }
        self.frame.metrics_key = Some(key);
    }
}

/// Everything the metrics of a frame are computed from: the pixels per point, the font
/// sizes in use (sorted `f32::to_bits`), the cell height adjustment, and the base font's
/// measured cell (`M`'s width and the row height, as bits), which changes with the fonts.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app) struct MetricsKey {
    pub(in crate::app) ppp: u32,
    pub(in crate::app) sizes: Vec<u32>,
    pub(in crate::app) cell_height_adjust: u32,
    pub(in crate::app) base_cell: (u32, u32),
}

/// Cell size in physical pixels (reported to the pty for image protocols).
pub(in crate::app) fn cell_px(ctx: &egui::Context, m: CellMetrics) -> (u16, u16) {
    let ppp = ctx.pixels_per_point();
    ((m.width * ppp) as u16, (m.height * ppp) as u16)
}

#[cfg(test)]
mod tests {
    use egui::Vec2;

    use crate::app::tests::TestApp;
    use crate::config::Config;
    use crate::render::CellMetrics;

    const SENTINEL: u32 = 12345;

    fn sentinel() -> CellMetrics {
        CellMetrics { width: 1.0, height: 1.0, baseline_offset: 0.0, font_size: 1.0, ppp: 1.0 }
    }

    fn settled() -> TestApp {
        let mut s = TestApp::new(Config::default(), Vec2::new(800.0, 600.0));
        s.frames(5);
        s.app.frame.metrics.insert(SENTINEL, sentinel());
        s
    }

    #[test]
    fn metrics_are_kept_while_nothing_changes() {
        let mut s = settled();
        s.frames(2);
        s.pass(|app, ctx| app.update_metrics(ctx));
        assert!(s.app.frame.metrics.contains_key(&SENTINEL), "nothing was rebuilt");
    }

    #[test]
    fn metrics_are_rebuilt_when_a_size_changes() {
        let mut s = settled();
        let id = s.app.focused_pane().unwrap();
        let size = s.app.cfg.font_size + 3.0;
        s.pass(|app, ctx| app.set_pane_font(ctx, id, Some(size)));
        assert!(!s.app.frame.metrics.contains_key(&SENTINEL));
        assert!(s.app.frame.metrics.contains_key(&size.to_bits()));
    }

    #[test]
    fn metrics_are_rebuilt_when_the_scale_changes() {
        let mut s = settled();
        s.pass(|app, ctx| {
            ctx.set_pixels_per_point(2.0);
            app.update_metrics(ctx);
        });
        // `set_pixels_per_point` applies on the next pass.
        s.pass(|app, ctx| app.update_metrics(ctx));
        assert!(!s.app.frame.metrics.contains_key(&SENTINEL));
        assert_eq!(s.app.frame.metrics[&s.app.cfg.font_size.to_bits()].ppp, 2.0);
    }
}
