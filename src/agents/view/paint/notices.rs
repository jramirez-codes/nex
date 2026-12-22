//! What the list shows besides its rows: the host notices (laid out first, then painted
//! over the list) and the empty state.

use crate::agents::view::paint::card::CARD_RADIUS;

use egui::{Align2, Painter, Pos2, Rect, Vec2};

use crate::agents::view::layout::Metrics;
use crate::agents::view::{Frame, SIDE, ui_font};
use crate::ui::overlays::notice::{self, Notice};
use crate::ui::theme::white_alpha;
use crate::ui::{icons, surfaces::paint};

/// The host notices laid out for a frame: each with its rect (before any swipe) and
/// presence, and how far down they push the list's content.
pub(in crate::agents::view) struct NotesLaid {
    pub items: Vec<(Notice, notice::Laid, Rect, f32)>,
    /// How far below the body's top the list's content starts: the notices' eased total
    /// height (0 with none).
    pub inset: f32,
    pub style: notice::Style,
}

/// Lay out the hosts that can't be watched, a quiet card each at the top of `area`, fading in
/// and out (`notices` holds each with its presence). They float over the list; `inset` is
/// how far the list's content starts below `area.top()`, which eases with them so the cards
/// glide rather than jump.
pub(in crate::agents::view) fn notes_layout(f: &Frame, p: &Painter, area: Rect, notices: &[(&Notice, f32)]) -> NotesLaid {
    const GAP: f32 = 8.0;
    let m = Metrics::for_width(area.width());
    let style = notice::Style { radius: CARD_RADIUS as f32, pad: Vec2::new(m.pad, 10.0), title: m.font2, detail: m.font3 };
    let width = (area.width() - 2.0 * SIDE).max(0.0);
    let mut y = area.top() + 6.0;
    let mut items = Vec::with_capacity(notices.len());
    for &(n, presence) in notices {
        let laid = notice::layout(p, n, width, f.theme, &style);
        let r = Rect::from_min_size(Pos2::new(area.left() + SIDE, y), Vec2::new(width, laid.height));
        y += (laid.height + GAP) * presence;
        items.push((n.clone(), laid, r, presence));
    }
    // Not the gap after the last one: the first section header's own room above its title
    // is the gap down to the list.
    let inset = if items.is_empty() { 0.0 } else { (y - area.top() - GAP).max(0.0) };
    NotesLaid { items, inset, style }
}

/// Paint the notices `laid` out, each as its `looks` entry says (in order). Returns each
/// one's close hit target as drawn.
pub(in crate::agents::view) fn paint_notes(f: &Frame, p: &Painter, laid: &NotesLaid, looks: &[notice::Look]) -> Vec<Rect> {
    if laid.items.iter().any(|(.., presence)| *presence < 1.0) {
        f.ui.ctx().request_repaint();
    }
    laid.items.iter().zip(looks).map(|((n, l, r, _), look)| notice::paint(p, *r, n, l, f.theme, &laid.style, look)).collect()
}

/// Nothing to show: no agents running.
pub(in crate::agents::view) fn empty_state(f: &Frame, p: &Painter, area: Rect) {
    let c = f.theme;
    let center = area.center() - Vec2::new(0.0, (area.height() * 0.08).min(36.0));
    let g = center - Vec2::new(0.0, 40.0);
    p.circle_filled(g, 28.0, white_alpha(10));
    icons::sparkle(p, g, 15.0, c.text_dim);
    p.text(center + Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, "No Agents Running", paint::bold(15.0), c.text_bright);
    let detail = "Start claude or codex in any pane to see it here.";
    paint::caption(
        p,
        Rect::from_center_size(center + Vec2::new(0.0, 28.0), Vec2::new((area.width() - 40.0).max(0.0), 18.0)),
        detail,
        ui_font(12.5),
        c.text_dim,
    );
}
