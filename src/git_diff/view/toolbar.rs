//! The Changes pane's toolbar: branch and ahead / behind, the filter and refresh.

use egui::{FontId, Painter, Pos2, Rect, Stroke, Vec2};

use crate::git_diff::view::{BRANCH_GLYPH, Frame, SIDE, refresh_icon};
use crate::git_diff::{Filter, GitDiff};
use crate::ui::icons::file_icons::paint_glyph;
use crate::ui::surfaces::paint;
use crate::ui::theme::{HAIRLINE, HOVER, white_alpha};
use crate::ui::widgets::{HoverShape, IconButton, Segmented};

impl GitDiff {
    /// Branch and ahead / behind on the left; the filter and refresh on the right.
    pub(super) fn toolbar(&mut self, f: &Frame, p: &Painter, bar: Rect) {
        let c = f.theme;
        let ctx = f.ui.ctx();
        p.line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0_f32, HAIRLINE));
        let cy = bar.center().y;

        // Refresh, at the far right; it spins while git runs.
        let r = Rect::from_center_size(Pos2::new(bar.right() - 24.0, cy), Vec2::splat(28.0));
        let loading = self.loading();
        if IconButton::new(r, f.id("refresh"), c.text_dim, c.text_bright).hover(HoverShape::Rounded(8), HOVER).tooltip("Refresh  (R)").show(
            f.ui,
            p,
            |p, r, col| {
                let turn = if loading { ctx.input(|i| i.time) as f32 * 5.0 } else { 0.0 };
                refresh_icon(p, r.shrink(7.0), col, turn, loading);
            },
        ) {
            self.refresh();
        }
        if loading {
            ctx.request_repaint();
        }
        let mut right = r.left() - 6.0;

        // The segmented filter, when there's room for it beside the branch.
        let counts = self.snapshot().map(|s| (s.unstaged.len(), s.staged.len()));
        if let Some((unstaged, staged)) = counts
            && bar.width() >= 420.0
        {
            let filters = [Filter::All, Filter::Unstaged, Filter::Staged];
            let labels = ["All".to_string(), format!("Changes {unstaged}"), format!("Staged {staged}")];
            let font = FontId::proportional(12.0);
            let mut seg = Segmented::new(f.id("segment")).font(font.clone()).glass();
            for l in &labels {
                seg = seg.text(l.clone(), p.layout_no_wrap(l.clone(), font.clone(), c.text).size().x + 22.0);
            }
            let track = Rect::from_min_size(Pos2::new(right - seg.width(), cy - 13.0), Vec2::new(seg.width(), 26.0));
            right = track.left() - 10.0;
            let on = filters.iter().position(|k| *k == self.filter).unwrap_or(0);
            if let Some(k) = seg.show(f.ui, p, track, on, &mut self.view.segment, f.theme) {
                self.set_filter(filters[k]);
            }
        }

        // The branch.
        let mut x = bar.left() + SIDE;
        let (label, ahead, behind) = match self.snapshot() {
            Some(s) => (s.branch.clone(), s.ahead, s.behind),
            None => (crate::uri::tilde(&self.dir), 0, 0),
        };
        paint_glyph(p, Pos2::new(x + 6.0, cy), 12.0, BRANCH_GLYPH, c.text_dim);
        x += 20.0;
        let mut room = right - x;
        let ab = match (ahead, behind) {
            (0, 0) => None,
            (a, 0) => Some(format!("↑{a}")),
            (0, b) => Some(format!("↓{b}")),
            (a, b) => Some(format!("↑{a} ↓{b}")),
        };
        let ab = ab.map(|t| p.layout_no_wrap(t, FontId::proportional(11.0), c.text_dim));
        if let Some(g) = &ab {
            room -= g.size().x + 22.0;
        }
        if room > 16.0 {
            let font = paint::bold(13.0);
            let w = p.layout_no_wrap(label.clone(), font.clone(), c.text_bright).size().x.min(room);
            paint::faded_text(p, Pos2::new(x, cy), &label, font, c.text_bright, room, 20.0);
            x += w + 10.0;
            if let Some(g) = ab {
                let pill = Rect::from_min_size(Pos2::new(x, cy - 9.0), Vec2::new(g.size().x + 14.0, 18.0));
                p.rect_filled(pill, 9, white_alpha(12));
                p.galley(Pos2::new(pill.left() + 7.0, cy - g.size().y / 2.0), g, c.text_dim);
            }
        }
    }
}
