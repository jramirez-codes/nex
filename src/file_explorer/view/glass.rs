//! The explorer's Liquid Glass: [`highlight`] marks selected items, as it marks cards in the
//! Agents pane; [`drop_target`] lights the folder that dragged files would drop into; and
//! [`floating`] is the surface of what floats over the listing (the action bar, the
//! type-to-find pill, the right-click menu). Each has a flat look for where glass can't draw.

use egui::{Color32, Painter, Rect, Stroke, StrokeKind};

use crate::file_explorer::view::items::ItemState;
use crate::ui::surfaces::glass::agents_highlight;
use crate::ui::surfaces::paint::glass_pill;
use crate::ui::theme::Theme;

/// The corner radius of a row's or tile's background.
pub(super) const ITEM_RADIUS: f32 = 8.0;
/// How strong the glass on a folder about to receive a drop is (1 is a highlight at rest).
const DROP_STRENGTH: f32 = 1.15;
/// The most still glasses on screen that sample what's behind them (see [`still_look`]).
const MOST_SAMPLED: usize = 8;

/// `accent`-tinted glass marking what's selected in `r`, `strength` strong (1 at rest).
pub(super) fn highlight(p: &Painter, r: Rect, radius: f32, accent: Color32, strength: f32) {
    draw(p, r, radius, accent, strength, Look::Sampled);
}

/// The still glass of one of several marked items, with the `look` [`still_look`] chose.
pub(super) fn still_highlight(p: &Painter, r: Rect, accent: Color32, look: Look) {
    draw(p, r, ITEM_RADIUS, accent, 1.0, look);
}

fn draw(p: &Painter, r: Rect, radius: f32, accent: Color32, strength: f32, look: Look) {
    if strength <= 0.01 {
        return;
    }
    if !egui_glass::is_active(p.ctx()) {
        p.rect_filled(r, radius, accent.gamma_multiply((0.25 * strength).min(0.36)));
        return;
    }
    let material = agents_highlight(accent, strength);
    match look {
        Look::Sampled => egui_glass::paint(p, r, radius, &material),
        Look::Panel => egui_glass::panel(p, r, radius, &material),
    }
}

/// How marked items' glass is drawn: bending and blurring what's behind it, or not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Look {
    Sampled,
    Panel,
}

/// The look of the still glass on the `visible` items. Each sampled glass captures and blurs
/// its backdrop, and only a dozen are kept between frames, so more than [`MOST_SAMPLED`] would
/// be made again on every repaint: they get glass that samples nothing.
pub(super) fn still_look<'a>(visible: impl Iterator<Item = &'a ItemState>) -> Look {
    if visible.filter(|s| s.glass).count() <= MOST_SAMPLED { Look::Sampled } else { Look::Panel }
}

/// The folder in `r` would receive the files being dragged: glass with an accent rim.
pub(super) fn drop_target(p: &Painter, r: Rect, radius: f32, accent: Color32) {
    highlight(p, r, radius, accent, DROP_STRENGTH);
    p.rect_stroke(r, radius, Stroke::new(1.5_f32, accent), StrokeKind::Inside);
}

/// A pill (or menu) floating over the listing: the tabs' and toasts' glass. Without glass its
/// fill is opaque, so the names under it don't show through its own text.
pub(super) fn floating(p: &Painter, r: Rect, radius: f32, c: &Theme) {
    if egui_glass::is_active(p.ctx()) {
        glass_pill(p, r, whole(radius));
    } else {
        floating_solid(p, r, radius, c);
    }
}

/// [`floating`] with an opaque fill, for what may lie over other text drawn as bright as its
/// own (a submenu over its menu, in a narrow window).
pub(super) fn floating_solid(p: &Painter, r: Rect, radius: f32, c: &Theme) {
    p.rect_filled(r, whole(radius), c.card.gamma_multiply(2.0).to_opaque());
    glass_pill(p, r, whole(radius));
}

fn whole(radius: f32) -> u8 {
    radius.round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_few_marked_items_have_glass_that_samples() {
        let items = |marked: usize| -> Vec<ItemState> {
            // Items with no glass of their own don't count.
            (0..marked + 30).map(|i| ItemState { glass: i < marked, ..Default::default() }).collect()
        };
        assert_eq!(still_look(items(2).iter()), Look::Sampled);
        assert_eq!(still_look(items(MOST_SAMPLED).iter()), Look::Sampled);
        assert_eq!(still_look(items(MOST_SAMPLED + 1).iter()), Look::Panel);
        assert_eq!(still_look(items(240).iter()), Look::Panel);
    }
}
