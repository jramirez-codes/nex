//! How the dialog looks: a glass sheet with the folders in a darker glass well, the new
//! folder's field under it in another, and the glass highlight on the pick.

use egui::{Color32, Id, Rect, RichText, Sense, Ui, Vec2};

use crate::app::workspace::panes::note_move::dialog::NoteMove;
use crate::app::workspace::panes::note_move::pick::Pick;
use crate::ui::icons::icon_folder;
use crate::ui::overlays::sheet;
use crate::ui::theme::Theme;

/// The width of what is in the sheet, in points (less when the window is narrower).
pub(super) const WIDTH: f32 = 372.0;

/// What was pressed in the dialog.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Did {
    Nothing,
    Cancel,
    Move,
}

/// The sheet's frame: rounder than other dialogs', to run along the wells in it.
pub(super) fn frame(ctx: &egui::Context, theme: &Theme, touch: bool) -> egui::Frame {
    sheet::card_frame(ctx, theme).corner_radius(if touch { 36 } else { 32 }).inner_margin(14.0)
}

/// The dialog's content. `folders` are those to pick from (empty: the notes folder's top), of
/// which `current` has the note and can't be picked. A click picks, in `ask`.
pub(super) fn show(ui: &mut Ui, theme: &Theme, ask: &mut NoteMove, folders: &[String], current: &str, touch: bool) -> Did {
    let row = if touch { 44.0 } else { 36.0 };
    ui.label(RichText::new(format!("Move “{}”", ask.title)).color(theme.text_bright));
    let mut target = Rect::NOTHING;
    for folder in folders {
        let pick = Pick::Folder(folder.clone());
        let sense = if folder == current { Sense::hover() } else { Sense::click() };
        let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), row), sense);
        if response.clicked() {
            ask.choose(pick.clone());
        }
        if ask.pick.as_ref() == Some(&pick) {
            target = rect;
        }
        icon_folder(ui.painter(), Rect::from_center_size(rect.left_center() + Vec2::new(16.0, 0.0), Vec2::new(16.0, 13.0)), theme.text);
        let label = if folder.is_empty() { "Notes (no folder)".to_string() } else { row_label(folder, |s| s.len() < 50) };
        ui.painter().text(rect.left_center() + Vec2::new(36.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(14.0), theme.text);
    }
    let id = Id::new("nex-note-move-name");
    if ask.typing {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let field = ui.add(egui::TextEdit::singleline(&mut ask.name).id(id).hint_text("New folder").desired_width(f32::INFINITY));
    ask.typing |= field.clicked();
    if field.changed() {
        ask.typed();
    }
    if ask.pick == Some(Pick::Field) {
        target = field.rect;
    }
    let lens = ask.lens.place(ui.ctx(), ask.pick.as_ref(), target);
    if let Some(at) = lens {
        ui.painter().rect_filled(at, if ask.lens.gliding() { 4.0 } else { 8.0 }, Color32::from_white_alpha(20));
    }
    ask.reveal = false;
    if let Some(error) = &ask.error {
        ui.label(RichText::new(error).color(theme.red));
    }
    let mut did = Did::Nothing;
    if ui.button("Cancel").clicked() {
        did = Did::Cancel;
    }
    if ui.add_enabled(ask.ready(), egui::Button::new("Move")).clicked() {
        did = Did::Move;
    }
    did
}

/// A folder's path as its row shows it, cut to what `fits` in the middle: its last folders and
/// its first tell it from others. A last name too long by itself is cut at its end, by the row.
fn row_label(folder: &str, fits: impl Fn(&str) -> bool) -> String {
    let parts: Vec<&str> = folder.split('/').collect();
    let whole = parts.join(" / ");
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if parts.len() == 1 || fits(&whole) {
        return whole;
    }
    let shorter = (2..parts.len()).map(|from| format!("{first} / \u{2026} / {}", parts[from..].join(" / "))).find(|s| fits(s));
    if let Some(shorter) = shorter {
        return shorter;
    }
    // The first name cut in its own middle, as names can differ only at their end.
    let between = if parts.len() == 2 { "" } else { " / \u{2026}" };
    let name: Vec<char> = first.chars().collect();
    let cut = (2..name.len()).rev().map(|keep| {
        let (head, tail) = (&name[..keep - keep / 2], &name[name.len() - keep / 2..]);
        format!("{}\u{2026}{}{between} / {last}", String::from_iter(head), String::from_iter(tail))
    });
    cut.into_iter().find(|s| fits(s)).unwrap_or_else(|| format!("\u{2026} / {last}"))
}
