//! A dialog on a glass sheet: a modal card over the window, its frame's fill tinting the
//! frosted glass behind it. The alerts, and the explorer's delete and Properties dialogs.

#![allow(dead_code)] // TEMP(run U): until the panes use it; removed when the parts are merged.

use egui::{Color32, Id, ModalResponse, Ui};
use egui_glass::Material;

use crate::ui::theme::Theme;

/// The plain dialog card: the popup frame on the theme's card color, rounded, with room
/// inside. Pass it to [`show`], or style a frame of your own.
pub fn card_frame(ctx: &egui::Context, theme: &Theme) -> egui::Frame {
    egui::Frame::popup(&ctx.style()).fill(theme.card).corner_radius(12).inner_margin(18.0)
}

/// Show `frame` as a modal glass sheet with id `id`, `width` points wide (narrower when the
/// window is), holding what `add` puts in it. `backdrop` dims the window behind it (egui's
/// default dimming when `None`). A click on the backdrop is in the response.
pub fn show<R>(
    ctx: &egui::Context,
    id: Id,
    frame: egui::Frame,
    width: f32,
    backdrop: Option<Color32>,
    add: impl FnOnce(&mut Ui) -> R,
) -> ModalResponse<R> {
    let mat = Material::SHEET.tinted(frame.fill.gamma_multiply(0.6));
    let mut modal = egui::Modal::new(id).frame(egui::Frame::NONE);
    if let Some(color) = backdrop {
        modal = modal.backdrop_color(color);
    }
    modal.show(ctx, |ui| {
        egui_glass::show(ui, frame, &mat, |ui| {
            ui.set_width(width.min(ctx.content_rect().width() - 48.0));
            add(ui)
        })
        .inner
    })
}
