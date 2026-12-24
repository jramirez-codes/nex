//! A dialog on a glass sheet: a modal card over the window, its frame's fill tinting the
//! frosted glass behind it. The alerts, and the explorer's delete and Properties dialogs.

use egui::{Color32, Id, ModalResponse, Ui};

use crate::ui::surfaces::screen;
use crate::ui::theme::Theme;

/// The plain dialog card: the popup frame on the theme's card color, rounded, with room
/// inside. Pass it to [`show`], or style a frame of your own.
pub fn card_frame(ctx: &egui::Context, theme: &Theme) -> egui::Frame {
    egui::Frame::popup(&ctx.style()).fill(theme.card).corner_radius(12).inner_margin(18.0)
}

/// Show `frame` as a modal glass sheet with id `id`, `width` points wide (narrower when the
/// window is), holding what `add` puts in it. `backdrop` dims the whole screen behind it, a
/// phone's system bars included (egui's default dimming when `None`); the sheet stays centered
/// in the area they leave free. A click on the backdrop is in the response.
pub fn show<R>(
    ctx: &egui::Context,
    id: Id,
    frame: egui::Frame,
    width: f32,
    backdrop: Option<Color32>,
    add: impl FnOnce(&mut Ui) -> R,
) -> ModalResponse<R> {
    let mat = crate::ui::surfaces::glass::sheet(frame.fill);
    let modal = egui::Modal::new(id).frame(egui::Frame::NONE);
    // egui's own backdrop stops at the content rect, so it only takes the clicks, and the dim
    // is painted here, first, under the sheet.
    let dim = backdrop.unwrap_or(modal.backdrop_color);
    modal.backdrop_color(Color32::TRANSPARENT).show(ctx, |ui| {
        let whole = screen::whole(ctx);
        let mut painter = ui.painter().clone();
        painter.set_clip_rect(whole);
        painter.rect_filled(whole, 0.0, dim);
        egui_glass::show(ui, frame, &mat, |ui| {
            ui.set_width(width.min(ctx.content_rect().width() - 48.0));
            add(ui)
        })
        .inner
    })
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, RawInput, Rect, Shape};

    use super::*;

    const DIM: Color32 = Color32::from_black_alpha(84);
    const SCREEN: Rect = Rect { min: Pos2::ZERO, max: Pos2::new(400.0, 800.0) };

    /// What [`shown`] saw on the last frame.
    struct Shown {
        /// The dims painted, each cut to its clip rect.
        dims: Vec<(Rect, Color32)>,
        sheet: Rect,
        /// egui's content rect.
        content: Rect,
    }

    /// Shows a sheet on [`SCREEN`], of which the system bars leave `free` (in pixels), until it
    /// has faded in.
    fn shown(free: Option<[f32; 4]>, backdrop: Option<Color32>) -> Shown {
        let ctx = egui::Context::default();
        let mut last = Shown { dims: Vec::new(), sheet: Rect::NOTHING, content: Rect::NOTHING };
        for frame in 0..4 {
            let mut raw = RawInput { screen_rect: Some(SCREEN), time: Some(f64::from(frame)), ..Default::default() };
            screen::keep_to_free_area(&ctx, &mut raw, free);
            let out = ctx.run(raw, |ctx| {
                last.content = ctx.content_rect();
                let frame = egui::Frame::new().fill(Color32::RED);
                last.sheet = show(ctx, Id::new("sheet"), frame, 200.0, backdrop, |ui| ui.label("Hello")).response.rect;
            });
            let dims = out.shapes.iter().filter_map(|s| match &s.shape {
                Shape::Rect(r) if ![Color32::TRANSPARENT, Color32::RED].contains(&r.fill) => Some((r.rect.intersect(s.clip_rect), r.fill)),
                _ => None,
            });
            last.dims = dims.collect();
        }
        last
    }

    fn assert_centered(sheet: Rect, area: Rect) {
        assert!((sheet.center() - area.center()).length() < 1.5, "{sheet:?} in {area:?}");
        assert!(area.contains_rect(sheet), "{sheet:?} in {area:?}");
    }

    #[test]
    fn the_dim_reaches_under_a_phones_system_bars() {
        // Portrait with the status bar and the keyboard; landscape with a notch on the left.
        for free in [[0.0, 40.0, 400.0, 500.0], [60.0, 0.0, 400.0, 780.0]] {
            let Shown { dims, sheet, content } = shown(Some(free), Some(DIM));
            let [l, t, r, b] = free;
            assert_eq!(content, Rect::from_min_max(Pos2::new(l, t), Pos2::new(r, b)));
            // Once: a second dim over the free area would leave the bars brighter than it.
            assert_eq!(dims, [(SCREEN, DIM)]);
            assert_centered(sheet, content);
        }
    }

    #[test]
    fn on_desktop_the_dim_covers_the_window() {
        let Shown { dims, sheet, content } = shown(None, None);
        assert_eq!(content, SCREEN);
        assert_eq!(dims, [(SCREEN, egui::Modal::new(Id::new("any")).backdrop_color)], "egui's own dimming");
        assert_centered(sheet, SCREEN);
    }
}
