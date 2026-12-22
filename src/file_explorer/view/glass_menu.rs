//! The right-click menu's rows on glass, drawn like the dropdown on note rows
//! (`ui/overlays/dropdown.rs`), and the "Open With" submenu that opens beside its row.

use egui::containers::menu::{SubMenu, menu_style};
use egui::{Align2, Color32, CursorIcon, Margin, Rect, Sense, Stroke, StrokeKind, Style, Ui, Vec2, WidgetInfo, WidgetType};

use crate::file_explorer::input::Command;
use crate::file_explorer::view::glass;
use crate::file_explorer::view::menu::{Action, Row};
use crate::ui::icons::file_icons::paint_glyph;
use crate::ui::overlays::edit_menu::{HEIGHT, MOUSE_HEIGHT};
use crate::ui::surfaces::paint::bold;
use crate::ui::theme::{ERROR, Theme, white_alpha};

/// The font size for a finger, and for a mouse.
const FONT: f32 = 15.0;
const MOUSE_FONT: f32 = 13.0;
/// The icon's side, a row's room left and right of its contents, and the icon-to-label gap.
const ICON: f32 = 16.0;
const PAD_X: f32 = 14.0;
const ICON_GAP: f32 = 8.0;
/// The least width of the menu and of its submenu.
const MIN_WIDTH: f32 = 200.0;
const SUB_MIN_WIDTH: f32 = 180.0;
const RADIUS: u8 = 12;
/// What a menu leaves free of the screen's height, and the least a row shrinks to for that.
const SCREEN_MARGIN: f32 = 16.0;
const MIN_ROW: f32 = 18.0;
/// The submenu row's arrow, and what screen readers (and tests) see after its label.
const ARROW: &str = "›";
const SPOKEN_ARROW: &str = "⏵";

/// The popup's style: no frame of its own (the submenu takes its frame from this too), so the
/// rows draw all there is to see.
pub(super) fn style(style: &mut Style) {
    menu_style(style);
    style.spacing.menu_margin = Margin::ZERO;
    style.spacing.item_spacing = Vec2::ZERO;
    style.visuals.window_fill = Color32::TRANSPARENT;
    style.visuals.window_stroke = Stroke::NONE;
    style.visuals.popup_shadow = egui::Shadow::NONE;
}

/// A row's height in a menu of `n` rows on a screen `screen` tall: the usual one for a finger or
/// a mouse, less if the menu wouldn't fit otherwise (a phone on its side).
pub(super) fn row_height(touch: bool, screen: f32, n: usize) -> f32 {
    let usual = if touch { HEIGHT } else { MOUSE_HEIGHT };
    usual.min((screen - SCREEN_MARGIN) / n.max(1) as f32).max(MIN_ROW)
}

/// The menu's column of `rows`. Returns the command of the row picked this frame, here or in
/// the submenu.
pub(super) fn column(ui: &mut Ui, rows: &[Row], touch: bool, c: &Theme) -> Option<Command> {
    any_column(ui, rows, touch, false, c)
}

/// [`column()`], or the submenu's (`sub`).
fn any_column(ui: &mut Ui, rows: &[Row], touch: bool, sub: bool, c: &Theme) -> Option<Command> {
    let font = bold(if touch { FONT } else { MOUSE_FONT });
    let height = row_height(touch, ui.ctx().content_rect().height(), rows.len());
    let text_width = |ui: &Ui, text: &str| ui.painter().layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE).size().x;
    let width = rows
        .iter()
        .map(|row| {
            let arrow = match row.action {
                Action::Submenu(_) => ICON_GAP + text_width(ui, ARROW),
                _ => 0.0,
            };
            PAD_X * 2.0 + ICON + ICON_GAP + text_width(ui, &row.label) + arrow
        })
        .fold(if sub { SUB_MIN_WIDTH } else { MIN_WIDTH }, f32::max);
    let (r, _) = ui.allocate_exact_size(Vec2::new(width, height * rows.len() as f32), Sense::hover());
    // The ui's own painter: it carries the popup's fade-in.
    let p = ui.painter().clone();
    // On a phone the submenu lies over its menu, whose labels mustn't show through.
    let surface = if sub { glass::floating_solid } else { glass::floating };
    surface(&p, r, f32::from(RADIUS), c);
    let mut picked = None;
    for (i, row) in rows.iter().enumerate() {
        let cell = Rect::from_min_size(r.min + Vec2::new(0.0, height * i as f32), Vec2::new(width, height));
        let dimmed = matches!(row.action, Action::Dimmed);
        let sense = if dimmed { Sense::hover() } else { Sense::click() };
        let mut resp = ui.interact(cell, ui.id().with((i, &row.label)), sense);
        if !dimmed {
            resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            if resp.is_pointer_button_down_on() {
                p.rect_filled(cell.shrink(3.0), 9.0, white_alpha(30));
            } else if resp.hovered() || resp.has_focus() {
                p.rect_filled(cell.shrink(3.0), 9.0, white_alpha(18));
            }
        }
        let spoken = match row.action {
            Action::Submenu(_) => format!("{} {SPOKEN_ARROW}", row.label),
            _ => row.label.clone(),
        };
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !dimmed, &spoken));
        if i > 0 && row.new_group {
            p.hline(cell.x_range().shrink(12.0), cell.top(), Stroke::new(1.0_f32, white_alpha(40)));
        }
        let ink = match (row.danger, dimmed) {
            (true, _) => ERROR,
            (_, true) => white_alpha(110),
            _ => Color32::WHITE,
        };
        let icon = egui::pos2(cell.left() + PAD_X + ICON / 2.0, cell.center().y);
        if let Some(glyph) = row.icon {
            paint_glyph(&p, icon, ICON, glyph, ink);
        }
        let label = egui::pos2(cell.left() + PAD_X + ICON + ICON_GAP, cell.center().y);
        p.text(label, Align2::LEFT_CENTER, &row.label, font.clone(), ink);
        match &row.action {
            Action::Run(command) => {
                if resp.clicked() {
                    ui.close();
                    picked = Some(*command);
                }
            }
            Action::Submenu(sub) => {
                p.text(egui::pos2(cell.right() - PAD_X, cell.center().y), Align2::RIGHT_CENTER, ARROW, font.clone(), ink);
                let inner = SubMenu::new().show(ui, &resp, |ui| any_column(ui, sub, touch, true, c));
                picked = picked.or(inner.and_then(|inner| inner.inner));
            }
            Action::Dimmed => {}
        }
    }
    p.rect_stroke(r, RADIUS, Stroke::new(1.0_f32, white_alpha(24)), StrokeKind::Inside);
    picked
}
