//! A team's glass card and its border, the tinted glass that marks what's selected or on
//! screen, where it goes on a row, and a member's hover highlight.

use crate::agents::view::paint::row::RowLook;

use egui::epaint::Shadow;
use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::ui::motion::glide::Lerp;
use crate::ui::theme::white_alpha;

/// A card's corners.
pub(in crate::agents::view) const CARD_RADIUS: u8 = 14;

/// How a team's card is drawn this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::agents::view) struct CardLook {
    /// Under the pointer, 0 to 1: a deeper shadow, a lighter fill and a brighter border.
    pub(in crate::agents::view) hover: f32,
}

/// A team's card at `r`, as main's cards are: a soft shadow, a faint fill, a light edge
/// along its top, its border. Whatever marks it (selected, on screen) is the tinted glass
/// drawn over it apart ([`glass`]): a card itself has no accent in any state.
pub(in crate::agents::view) fn card(p: &Painter, r: Rect, look: &CardLook) {
    let hover = look.hover.min(1.0);
    let shadow = Shadow { offset: [0, 2], blur: 12, spread: 0, color: Color32::from_black_alpha((28.0 + 24.0 * hover) as u8) };
    p.add(shadow.as_shape(r, CARD_RADIUS));
    p.rect_filled(r, CARD_RADIUS, white_alpha((8.0 + 7.0 * hover) as u8));
    let inset = CARD_RADIUS as f32 + 2.0;
    p.line_segment([Pos2::new(r.left() + inset, r.top() + 1.0), Pos2::new(r.right() - inset, r.top() + 1.0)], Stroke::new(1.0_f32, white_alpha(14)));
    let (color, width) = card_border(look);
    // Inside the card, so no clip at its edge cuts it.
    p.rect_stroke(r, CARD_RADIUS, Stroke::new(width, color), StrokeKind::Inside);
}

/// A card's border: a white hairline, brighter under the pointer.
pub(in crate::agents::view) fn card_border(look: &CardLook) -> (Color32, f32) {
    (Color32::lerp(white_alpha(14), white_alpha(30), look.hover.min(1.0)), 1.0)
}

/// How strong the glass is on what's highlighted at rest (selected, or on screen in the
/// focused pane), on what's held down, and on what's on screen in another pane.
pub(in crate::agents::view) const GLASS_FULL: f32 = 1.0;
pub(in crate::agents::view) const GLASS_PRESSED: f32 = 1.15;
pub(in crate::agents::view) const GLASS_FAINT: f32 = 0.4;

/// The glass at `r` (`radius` round), `strength` strong: a piece of accent-tinted Liquid
/// Glass over its card or row, its content painted on it after; where glass can't draw, a
/// translucent accent fill as strong, with no border.
pub(in crate::agents::view) fn glass(p: &Painter, r: Rect, radius: f32, strength: f32, accent: Color32) {
    if strength <= 0.01 {
        return;
    }
    if egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, r, radius, &crate::ui::surfaces::glass::agents_highlight(accent, strength));
    } else {
        p.rect_filled(r, radius, glass_fill(accent, strength));
    }
}

/// The glass's flat fill (where glass can't draw), `accent` tinted, `strength` strong.
pub(in crate::agents::view) fn glass_fill(accent: Color32, strength: f32) -> Color32 {
    accent.gamma_multiply((0.24 * strength).min(0.36))
}

/// How round a member's highlight (and the selection's glass on it) is.
pub(in crate::agents::view) const MEMBER_RADIUS: u8 = 10;

/// A member's highlight in from its row's rect: across, and down (from the row next to it).
const MEMBER_INSET: Vec2 = Vec2::new(4.0, 1.5);

/// Where a member's highlight and Viewing ring go: its row, inset inside its team's card.
pub(in crate::agents::view) fn member_rect(r: Rect, last: bool) -> Rect {
    let mut m = r.shrink2(Vec2::new(MEMBER_INSET.x, MEMBER_INSET.y));
    // A card's last row ends at the card's edge: kept off it as off the sides.
    if last {
        m.max.y = r.max.y - MEMBER_INSET.x;
    }
    m
}

/// The glass on a row whose rect (on screen) is `r`, and how round: a team's top row's
/// is its own row, as round as its card's corners (a lone agent's card is its one row, so
/// its glass is its card's); a member's is inset in its card ([`member_rect`]).
pub(in crate::agents::view) fn row_glass(r: Rect, top: bool, last: bool) -> (Rect, f32) {
    if top { (r, CARD_RADIUS as f32) } else { (member_rect(r, last), MEMBER_RADIUS as f32) }
}

/// A member's hover highlight (selected or on screen, its glass is drawn under it apart).
pub(super) fn highlight(p: &Painter, r: Rect, look: &RowLook) {
    let radius = MEMBER_RADIUS;
    // Selected or on screen, it's marked by the glass drawn under it (see [`glass`]).
    if !look.selected && look.hover > 0.0 {
        p.rect_filled(r, radius, white_alpha((15.0 * look.hover.min(1.0)) as u8));
    }
}
