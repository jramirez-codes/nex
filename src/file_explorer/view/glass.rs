//! The explorer's Liquid Glass: [`highlight`] marks selected items, as it marks cards in the
//! Agents pane; [`drop_target`] lights the folder that dragged files would drop into; and
//! [`floating`] is the surface of what floats over the listing (the action bar, the
//! type-to-find pill, the right-click menu). Each has a flat look for where glass can't draw.

use egui::{Color32, Painter, Rect, Stroke, StrokeKind};

use crate::ui::glass::agents_highlight;
use crate::ui::paint::glass_pill;
use crate::ui::theme::Theme;

/// How strong the glass on a folder about to receive a drop is (1 is a highlight at rest).
const DROP_STRENGTH: f32 = 1.15;

/// `accent`-tinted glass marking what's selected in `r`, `strength` strong (1 at rest).
pub(super) fn highlight(p: &Painter, r: Rect, radius: f32, accent: Color32, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    if egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, r, radius, &agents_highlight(accent, strength));
    } else {
        p.rect_filled(r, radius, accent.gamma_multiply((0.25 * strength).min(0.36)));
    }
}

/// The folder in `r` would receive the files being dragged: glass with an accent rim.
pub(super) fn drop_target(p: &Painter, r: Rect, radius: f32, accent: Color32) {
    highlight(p, r, radius, accent, DROP_STRENGTH);
    p.rect_stroke(r, radius, Stroke::new(1.5_f32, accent), StrokeKind::Inside);
}

/// A pill (or menu) floating over the listing: the tabs' and toasts' glass. Without glass its
/// fill is opaque, so the names under it don't show through its own text.
pub(super) fn floating(p: &Painter, r: Rect, radius: f32, c: &Theme) {
    let radius = radius.round().clamp(0.0, 255.0) as u8;
    if !egui_glass::is_active(p.ctx()) {
        p.rect_filled(r, radius, c.card.gamma_multiply(2.0).to_opaque());
    }
    glass_pill(p, r, radius);
}
