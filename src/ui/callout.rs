//! The dark edit callout a phone shows on a long press ("Copy | Paste"), as iOS draws it: a
//! row of words on a rounded dark pill, floating above the place that was pressed. The
//! connect screen shows it over a field, terminals over the pressed text. It stays until one
//! of its words is tapped or a tap lands somewhere else.

use egui::epaint::Shadow;
use egui::{Align2, Color32, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::ui::theme::white_alpha;

/// A pill's height, and the room around each word.
const HEIGHT: f32 = 38.0;
const PAD_X: f32 = 18.0;
const RADIUS: u8 = 10;
const FONT: f32 = 15.0;
/// A press held longer than this is a new long press, not a tap elsewhere.
const TAP: f64 = 0.3;

/// What became of a callout this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Callout {
    /// Still showing.
    Open,
    /// Its word at this index was tapped.
    Tapped(usize),
    /// A tap landed somewhere else: close it.
    Dismissed,
}

/// Show the callout `id` with `words`, centred above `anchor` (the top of what was pressed),
/// kept inside `screen`. Draws on the foreground layer, over everything. Also returns where
/// it is, so a press on it isn't taken by what lies under it too.
pub fn callout(ctx: &egui::Context, id: Id, anchor: Pos2, screen: Rect, words: &[&str]) -> (Callout, Rect) {
    let font = FontId::proportional(FONT);
    let widths: Vec<f32> =
        words.iter().map(|w| ctx.fonts_mut(|f| f.layout_no_wrap((*w).to_owned(), font.clone(), Color32::WHITE).size().x) + 2.0 * PAD_X).collect();
    let size = Vec2::new(widths.iter().sum::<f32>().max(HEIGHT), HEIGHT);
    let mut rect = Rect::from_center_size(Pos2::new(anchor.x, anchor.y - size.y / 2.0 - 4.0), size);
    // Kept on screen: inside it sideways, and below the top (under the press if need be).
    let dx = (screen.left() + 8.0 - rect.left()).max(0.0) + (screen.right() - 8.0 - rect.right()).min(0.0);
    rect = rect.translate(Vec2::new(dx, 0.0));
    if rect.top() < screen.top() + 4.0 {
        rect = rect.translate(Vec2::new(0.0, screen.top() + 4.0 - rect.top()));
    }

    let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(size, Sense::hover());
        let p = ui.painter().clone();
        p.add(Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(r, RADIUS));
        p.rect_filled(r, RADIUS, Color32::from_gray(52));
        let mut tapped = None;
        let mut x = r.left();
        for (i, (word, w)) in words.iter().zip(&widths).enumerate() {
            let cell = Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(*w, r.height()));
            let resp = ui.interact(cell, id.with(i), Sense::click());
            if resp.is_pointer_button_down_on() {
                p.rect_filled(cell, RADIUS, Color32::from_gray(70));
            }
            if i > 0 {
                p.vline(cell.left(), cell.y_range().shrink(9.0), Stroke::new(1.0_f32, white_alpha(40)));
            }
            p.text(cell.center(), Align2::CENTER_CENTER, *word, font.clone(), Color32::WHITE);
            if resp.clicked() {
                tapped = Some(i);
            }
            x += w;
        }
        p.rect_stroke(r, RADIUS, Stroke::new(1.0_f32, white_alpha(24)), StrokeKind::Inside);
        tapped
    });
    if let Some(i) = area.inner {
        return (Callout::Tapped(i), rect);
    }
    let tapped_elsewhere = ctx.input(|i| i.pointer.any_pressed())
        && !area.response.contains_pointer()
        && !ctx.input(|i| i.pointer.any_down() && i.pointer.press_start_time().is_some_and(|t| i.time - t > TAP));
    (if tapped_elsewhere { Callout::Dismissed } else { Callout::Open }, rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { min: Pos2::new(0.0, 0.0), max: Pos2::new(400.0, 800.0) };

    /// One frame with `events`, showing ["Copy", "Paste"] above `anchor`.
    fn frame(ctx: &egui::Context, anchor: Pos2, events: Vec<egui::Event>) -> (Callout, Rect) {
        let input = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
        let mut out = None;
        let _ = ctx.run(input, |ctx| out = Some(callout(ctx, Id::new("test"), anchor, SCREEN, &["Copy", "Paste"])));
        out.expect("ran")
    }

    fn press(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    #[test]
    fn a_tap_on_a_word_picks_it() {
        let ctx = egui::Context::default();
        let anchor = Pos2::new(200.0, 400.0);
        // An area is measured, unseen, on its first frame; it takes taps from the second.
        frame(&ctx, anchor, vec![]);
        let (shown, rect) = frame(&ctx, anchor, vec![]);
        assert_eq!(shown, Callout::Open);
        assert!(rect.bottom() < anchor.y, "above the press");
        // Paste is the right-hand word.
        let at = Pos2::new(rect.right() - 10.0, rect.center().y);
        frame(&ctx, anchor, vec![egui::Event::PointerMoved(at), press(at, true)]);
        let (shown, _) = frame(&ctx, anchor, vec![press(at, false)]);
        assert_eq!(shown, Callout::Tapped(1));
    }

    #[test]
    fn a_tap_elsewhere_dismisses_it() {
        let ctx = egui::Context::default();
        let anchor = Pos2::new(200.0, 400.0);
        frame(&ctx, anchor, vec![]);
        let at = Pos2::new(50.0, 700.0);
        let (shown, _) = frame(&ctx, anchor, vec![egui::Event::PointerMoved(at), press(at, true)]);
        assert_eq!(shown, Callout::Dismissed);
    }

    #[test]
    fn it_stays_on_screen() {
        let ctx = egui::Context::default();
        let (_, rect) = frame(&ctx, Pos2::new(2.0, 5.0), vec![]);
        assert!(rect.left() >= SCREEN.left() && rect.top() >= SCREEN.top(), "{rect:?}");
        let (_, rect) = frame(&ctx, Pos2::new(399.0, 400.0), vec![]);
        assert!(rect.right() <= SCREEN.right(), "{rect:?}");
    }
}
