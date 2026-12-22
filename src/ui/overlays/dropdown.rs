//! A Liquid Glass dropdown menu under a button: a column of icon-and-label rows on a glass
//! pill, drawn as the edit menu's buttons are. It is an egui [`Popup`], so Escape, Android's
//! Back and a click elsewhere close it, and it is kept inside the window.

use eframe::egui::{self, Align2, Color32, Id, Painter, Popup, Rect, Response, Sense, Stroke, StrokeKind, Vec2};

use crate::ui::overlays::edit_menu::{HEIGHT, MOUSE_HEIGHT};
use crate::ui::surfaces::paint::{bold, glass_pill};
use crate::ui::theme::{ERROR, white_alpha};

/// The font size for a finger, and for a mouse.
const FONT: f32 = 15.0;
const MOUSE_FONT: f32 = 13.0;
/// The icon's side, a row's room left and right of its contents, and the icon-to-label gap.
const ICON: f32 = 16.0;
const PAD_X: f32 = 14.0;
const ICON_GAP: f32 = 8.0;
const MIN_WIDTH: f32 = 132.0;
const RADIUS: u8 = 12;

/// One of the dropdown's rows.
pub struct DropdownItem<'a> {
    pub label: &'a str,
    pub icon: fn(&Painter, Rect, Color32),
    /// Drawn in red: it destroys something.
    pub danger: bool,
}

/// The id of the dropdown under `button`, to open it from elsewhere (`egui::Popup::open_id`).
pub fn dropdown_id(button: &Response) -> Id {
    button.id.with("dropdown")
}

/// Shows the glass dropdown of `items` under `button` while it is open; a click on `button`
/// opens or closes it. Returns the index of the item picked this frame.
pub fn dropdown(button: &Response, items: &[DropdownItem<'_>]) -> Option<usize> {
    let id = dropdown_id(button);
    let shown = Popup::menu(button).id(id).frame(egui::Frame::NONE).gap(4.0).align(egui::RectAlign::BOTTOM_END).show(|ui| rows(ui, id, items));
    shown.and_then(|s| s.inner)
}

fn rows(ui: &mut egui::Ui, id: Id, items: &[DropdownItem<'_>]) -> Option<usize> {
    let touch = ui.ctx().input(|i| i.has_touch_screen());
    let (height, font) = if touch { (HEIGHT, bold(FONT)) } else { (MOUSE_HEIGHT, bold(MOUSE_FONT)) };
    let width = items
        .iter()
        .map(|item| {
            let label = ui.painter().layout_no_wrap(item.label.to_owned(), font.clone(), Color32::WHITE);
            PAD_X * 2.0 + ICON + ICON_GAP + label.size().x
        })
        .fold(MIN_WIDTH, f32::max);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, height * items.len() as f32), Sense::hover());
    // The ui's own painter: it carries the popup's fade-in.
    let p = ui.painter().clone();
    glass_pill(&p, r, RADIUS);
    let mut picked = None;
    for (i, item) in items.iter().enumerate() {
        let cell = Rect::from_min_size(r.min + Vec2::new(0.0, height * i as f32), Vec2::new(width, height));
        let resp = ui.interact(cell, id.with(i), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.is_pointer_button_down_on() {
            p.rect_filled(cell.shrink(3.0), 9.0, white_alpha(30));
        } else if resp.hovered() {
            p.rect_filled(cell.shrink(3.0), 9.0, white_alpha(18));
        }
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, item.label));
        if i > 0 {
            p.hline(cell.x_range().shrink(12.0), cell.top(), Stroke::new(1.0_f32, white_alpha(40)));
        }
        let ink = if item.danger { ERROR } else { Color32::WHITE };
        let icon = Rect::from_min_size(egui::pos2(cell.left() + PAD_X, cell.center().y - ICON / 2.0), Vec2::splat(ICON));
        (item.icon)(&p, icon, ink);
        p.text(egui::pos2(icon.right() + ICON_GAP, cell.center().y), Align2::LEFT_CENTER, item.label, font.clone(), ink);
        if resp.clicked() {
            ui.close();
            picked = Some(i);
        }
    }
    p.rect_stroke(r, RADIUS, Stroke::new(1.0_f32, white_alpha(24)), StrokeKind::Inside);
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, pos2};

    const SCREEN: Rect = Rect { min: Pos2::new(0.0, 0.0), max: Pos2::new(400.0, 800.0) };
    const BUTTON: Rect = Rect { min: Pos2::new(300.0, 100.0), max: Pos2::new(332.0, 132.0) };
    /// The radius of the test icon's circle, to find it among the shapes.
    const MARK: f32 = 7.25;

    fn mark(p: &Painter, r: Rect, c: Color32) {
        p.circle_filled(r.center(), MARK, c);
    }

    const ITEMS: [DropdownItem<'static>; 2] =
        [DropdownItem { label: "Rename", icon: mark, danger: false }, DropdownItem { label: "Delete", icon: mark, danger: true }];

    /// A plain context (no glass), with the bold UI family bound to the default fonts.
    fn plain_ctx() -> egui::Context {
        let mut defs = egui::FontDefinitions::default();
        let prop = defs.families[&egui::FontFamily::Proportional].clone();
        defs.families.insert(egui::FontFamily::Name(crate::ui::surfaces::paint::UI_BOLD.into()), prop);
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    fn press(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// One frame at `time` with `events`: what was picked, and the frame's output.
    fn frame(ctx: &egui::Context, time: &mut f64, events: Vec<egui::Event>) -> (Option<usize>, egui::FullOutput) {
        *time += 0.05;
        let input = egui::RawInput { screen_rect: Some(SCREEN), time: Some(*time), events, ..Default::default() };
        let mut picked = None;
        let out = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let button = ui.interact(BUTTON, Id::new("button"), Sense::click());
                picked = dropdown(&button, &ITEMS);
            });
        });
        (picked, out)
    }

    /// A click at `at` and a few frames after it: every item picked on the way.
    fn click(ctx: &egui::Context, time: &mut f64, at: Pos2) -> Vec<usize> {
        let mut frames = vec![vec![egui::Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)]];
        frames.extend([vec![], vec![], vec![]]);
        frames.into_iter().filter_map(|events| frame(ctx, time, events).0).collect()
    }

    /// The middle of item `i`: the menu's right edge is under the button's.
    fn item_at(i: usize) -> Pos2 {
        pos2(BUTTON.right() - MIN_WIDTH / 2.0, BUTTON.bottom() + 4.0 + MOUSE_HEIGHT * (i as f32 + 0.5))
    }

    fn opened() -> (egui::Context, f64) {
        let ctx = plain_ctx();
        let mut time = 1.0;
        frame(&ctx, &mut time, vec![]);
        assert!(click(&ctx, &mut time, BUTTON.center()).is_empty());
        assert!(Popup::is_any_open(&ctx), "a click on the button opens it");
        (ctx, time)
    }

    #[test]
    fn a_click_on_an_item_picks_it_and_closes_the_menu() {
        let (ctx, mut time) = opened();
        assert_eq!(click(&ctx, &mut time, item_at(1)), vec![1]);
        assert!(!Popup::is_any_open(&ctx));
    }

    #[test]
    fn a_click_elsewhere_and_escape_close_it_with_nothing_picked() {
        let (ctx, mut time) = opened();
        assert!(click(&ctx, &mut time, pos2(40.0, 600.0)).is_empty());
        assert!(!Popup::is_any_open(&ctx));

        let (ctx, mut time) = opened();
        let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        assert_eq!(frame(&ctx, &mut time, vec![escape]).0, None);
        frame(&ctx, &mut time, vec![]);
        assert!(!Popup::is_any_open(&ctx));
    }

    #[test]
    fn it_draws_each_label_and_icon_without_glass() {
        fn walk(shape: &egui::Shape, labels: &mut Vec<String>, marks: &mut usize) {
            match shape {
                egui::Shape::Text(t) => labels.push(t.galley.text().to_owned()),
                egui::Shape::Circle(c) if c.radius == MARK => *marks += 1,
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, labels, marks)),
                _ => {}
            }
        }
        let (ctx, mut time) = opened();
        let out = frame(&ctx, &mut time, vec![]).1;
        let (mut labels, mut marks) = (Vec::new(), 0);
        out.shapes.iter().for_each(|c| walk(&c.shape, &mut labels, &mut marks));
        assert_eq!(labels, ["Rename", "Delete"]);
        assert_eq!(marks, 2);
    }
}
