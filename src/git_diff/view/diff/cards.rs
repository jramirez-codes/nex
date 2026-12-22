//! The frames around a diff's lines: a hunk's card with its caption, and the capsule that
//! shows a file's share of additions and removals.

use egui::epaint::CornerRadius;
use egui::{FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::git_diff::git::diff::Hunk;
use crate::git_diff::view::{HUNK_CAPTION_H, HUNK_RADIUS, mono, opaque};
use crate::ui::surfaces::paint;
use crate::ui::theme::{Theme, white_alpha};

/// The share bar's corner radius.
const BAR_RADIUS: u8 = 3;
/// The space between a caption's text and the card's sides.
const CAPTION_PAD: f32 = 12.0;

/// A slim capsule split between additions (green) and removals (red).
pub(super) fn share_bar(p: &Painter, r: Rect, added: u32, removed: u32, c: &Theme) {
    p.rect_filled(r, BAR_RADIUS, white_alpha(16));
    let total = (added + removed) as f32;
    if total <= 0.0 {
        return;
    }
    let split = r.left() + r.width() * added as f32 / total;
    let clip = p.with_clip_rect(r);
    if added > 0 {
        let left = CornerRadius { nw: BAR_RADIUS, sw: BAR_RADIUS, ne: 0, se: 0 };
        clip.rect_filled(Rect::from_min_max(r.min, Pos2::new(split, r.bottom())), left, c.green);
    }
    if removed > 0 {
        let right = CornerRadius { nw: 0, sw: 0, ne: BAR_RADIUS, se: BAR_RADIUS };
        clip.rect_filled(Rect::from_min_max(Pos2::new(split, r.top()), r.max), right, c.red);
    }
    // Keep a hairline gap between the two, like a segmented gauge.
    if added > 0 && removed > 0 {
        clip.line_segment([Pos2::new(split, r.top()), Pos2::new(split, r.bottom())], Stroke::new(1.5_f32, opaque(c.card)));
    }
}

/// A hunk's rounded card and its caption: the enclosing function, and the line ranges.
pub(super) fn hunk_card(p: &Painter, card: Rect, h: &Hunk, c: &Theme) {
    p.rect_filled(card, HUNK_RADIUS, white_alpha(5));
    p.rect_stroke(card, HUNK_RADIUS, Stroke::new(1.0_f32, white_alpha(13)), StrokeKind::Inside);
    let cap = Rect::from_min_size(card.min, Vec2::new(card.width(), HUNK_CAPTION_H));
    p.rect_filled(cap, CornerRadius { nw: HUNK_RADIUS, ne: HUNK_RADIUS, sw: 0, se: 0 }, white_alpha(4));
    p.line_segment([cap.left_bottom() + Vec2::new(1.0, 0.0), cap.right_bottom() - Vec2::new(1.0, 0.0)], Stroke::new(1.0_f32, white_alpha(10)));
    let cy = cap.center().y;
    let ranges = format!("−{},{}  +{},{}", h.old_start, h.old_len, h.new_start, h.new_len);
    let rg = p.layout_no_wrap(ranges, mono(10.5), c.text_dim.gamma_multiply(0.7));
    let rx = cap.right() - CAPTION_PAD - rg.size().x;
    let rgh = rg.size().y;
    p.galley(Pos2::new(rx, cy - rgh / 2.0), rg, c.text_dim);
    let label = if h.context.is_empty() {
        let end = h.new_start + h.new_len.saturating_sub(1);
        if h.new_len <= 1 { format!("Line {}", h.new_start) } else { format!("Lines {}–{end}", h.new_start) }
    } else {
        h.context.clone()
    };
    let font = if h.context.is_empty() { FontId::proportional(12.0) } else { mono(11.5) };
    let room = (rx - cap.left() - 2.0 * CAPTION_PAD).max(0.0);
    paint::faded_text(p, Pos2::new(cap.left() + CAPTION_PAD, cy), &label, font, c.text_dim, room, 20.0);
}
