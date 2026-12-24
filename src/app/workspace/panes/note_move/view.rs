//! How the dialog looks: a glass sheet with the folders in a darker glass well, the new
//! folder's field under it in another, and the glass highlight on the pick.

use std::sync::Arc;

use egui::scroll_area::ScrollBarVisibility;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Color32, FontId, Galley, Id, Margin, Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, UiBuilder,
    Vec2, WidgetInfo, WidgetType,
};

use crate::app::workspace::panes::note_move::dialog::NoteMove;
use crate::app::workspace::panes::note_move::pick::Pick;
use crate::ui::icons::{icon_folder, icon_folder_new, tile};
use crate::ui::overlays::sheet;
use crate::ui::surfaces::glass;
use crate::ui::surfaces::paint::bold;
use crate::ui::theme::{Theme, lighten};

/// The width of what is in the sheet, in points (less when the window is narrower).
pub(super) const WIDTH: f32 = 372.0;

/// The frame's margin around the sheet's content.
const MARGIN: f32 = 14.0;

/// What was pressed in the dialog.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Did {
    Nothing,
    Cancel,
    Move,
}

/// The sheet's frame: rounder than other dialogs', to run along the wells in it.
pub(super) fn frame(ctx: &egui::Context, theme: &Theme, touch: bool) -> egui::Frame {
    sheet::card_frame(ctx, theme).corner_radius(if touch { 36 } else { 32 }).inner_margin(MARGIN)
}

/// The dialog's measures, larger under a finger.
#[derive(Clone, Copy)]
struct Sizes {
    row: f32,
    text: f32,
    small: f32,
    title: f32,
    /// The highlight's corners; the group's, around it, are 4 more.
    radius: f32,
    /// Between the title and the group.
    under_title: f32,
}

impl Sizes {
    fn new(touch: bool) -> Self {
        if touch {
            Self { row: 44.0, text: 16.0, small: 13.0, title: 19.0, radius: 18.0, under_title: 18.0 }
        } else {
            Self { row: 36.0, text: 14.0, small: 12.0, title: 18.0, radius: 14.0, under_title: 16.0 }
        }
    }

    /// The height of the field and of the buttons, which are pills.
    fn pill(self) -> f32 {
        self.row + 4.0
    }
}

/// Where the parts of the dialog go.
struct Places {
    whole: Rect,
    title: Pos2,
    group: Rect,
    field: Rect,
    cancel: Rect,
    confirm: Rect,
}

/// The height of the group of `rows` folders: all of them, up to half the screen and to
/// what leaves room for the `rest` of the sheet, but never less than one row.
fn list_height(rows: usize, row: f32, screen: f32, rest: f32) -> f32 {
    let most = (screen * 0.5).min(screen - rest - 24.0).max(row + 8.0);
    (rows as f32 * row + 8.0).min(most)
}

/// Dim text: `text_dim` is too weak over a bright wallpaper.
fn dim(theme: &Theme) -> Color32 {
    theme.text.gamma_multiply(0.78)
}

/// One line of `text`, cut with an ellipsis at `width`.
fn line(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}

/// Draw `galley` from `left`, centred on `y`.
fn put_line(p: &Painter, left: f32, y: f32, galley: Arc<Galley>, color: Color32) {
    p.galley(Pos2::new(left, y - galley.size().y / 2.0), galley, color);
}

/// Allocate the whole dialog and place its parts in it.
fn places(ui: &mut Ui, sizes: Sizes, title_height: f32, rows: usize) -> Places {
    let width = ui.available_width();
    let pill = sizes.pill();
    let above = 8.0 + title_height + sizes.under_title;
    let below = 12.0 + pill + 28.0 + pill;
    let screen = ui.ctx().content_rect().height();
    let list = list_height(rows, sizes.row, screen, above + below + 2.0 * MARGIN);
    let (whole, _) = ui.allocate_exact_size(Vec2::new(width, above + list + below), Sense::hover());
    let group = Rect::from_min_size(Pos2::new(whole.left(), whole.top() + above), Vec2::new(width, list));
    let field = Rect::from_min_size(Pos2::new(whole.left(), group.bottom() + 12.0), Vec2::new(width, pill));
    let button = Vec2::new((width - 12.0) / 2.0, pill);
    let cancel = Rect::from_min_size(Pos2::new(whole.left(), field.bottom() + 28.0), button);
    let confirm = cancel.translate(Vec2::new(button.x + 12.0, 0.0));
    Places { whole, title: Pos2::new(whole.left() + 14.0, whole.top() + 8.0), group, field, cancel, confirm }
}

/// The dialog's content. `folders` are those to pick from (empty: the notes folder's top), of
/// which `current` has the note and can't be picked. A click picks, in `ask`.
pub(super) fn show(ui: &mut Ui, theme: &Theme, ask: &mut NoteMove, folders: &[String], current: &str, touch: bool) -> Did {
    let sizes = Sizes::new(touch);
    let title = format!("Move “{}”", ask.title);
    let title = line(ui.painter(), &title, bold(sizes.title), theme.text_bright, ui.available_width() - 28.0);
    let at = places(ui, sizes, title.size().y, folders.len());

    // The title goes first: its text keeps the wells from sharing the sheet's backdrop capture.
    ui.painter().galley(at.title, title, theme.text_bright);
    egui_glass::paint(ui.painter(), at.group, sizes.radius + 4.0, &glass::well());
    egui_glass::paint(ui.painter(), at.field, at.field.height() / 2.0, &glass::well());
    // The highlight's place in the paint order; where it goes is known once the rows are.
    let slot = ui.painter().add(Shape::Noop);

    let (row, viewport) = rows(ui, theme, sizes, ask, folders, current, at.group.shrink(4.0), touch);
    field(ui, theme, sizes, ask, at.field);

    let target = match ask.pick {
        Some(Pick::Field) => Some(at.field),
        Some(Pick::Folder(_)) => row,
        None => None,
    };
    let pick = target.and(ask.pick.as_ref());
    if let Some(lit) = ask.lens.place(ui.ctx(), pick, target.unwrap_or(Rect::NOTHING)) {
        highlight(ui, theme, sizes, ask, &at, lit, viewport, slot);
    }
    ask.reveal = false;

    if let Some(error) = &ask.error {
        let color = lighten(theme.red, 0.45);
        let galley = line(ui.painter(), error, FontId::proportional(sizes.small), color, at.field.width() - 28.0);
        put_line(ui.painter(), at.field.left() + 14.0, at.field.bottom() + 14.0, galley, color);
    }
    buttons(ui, theme, sizes, ask.ready(), &at)
}

/// Draw the highlight at `lit`, in the `slot` kept for it under the rows.
#[allow(clippy::too_many_arguments)]
fn highlight(ui: &Ui, theme: &Theme, sizes: Sizes, ask: &NoteMove, at: &Places, lit: Rect, viewport: Rect, slot: egui::layers::ShapeIdx) {
    // Its corners turn into the field's as it goes down to it.
    let down = (lit.center().y - at.group.bottom()) / (at.field.center().y - at.group.bottom());
    let radius = egui::lerp(sizes.radius..=at.field.height() / 2.0, down.clamp(0.0, 1.0));
    let on_row = matches!(ask.pick, Some(Pick::Folder(_))) && !ask.lens.gliding();
    let clip = if on_row { viewport } else { at.whole };
    let color = if ask.error.is_some() { theme.red } else { theme.accent };
    // `shape`, not `paint`: it never shares a capture, so it bends the well under it, tint included.
    let shape = egui_glass::shape(ui.painter(), lit, radius, &glass::pick(color));
    ui.painter().with_clip_rect(clip).set(slot, shape);
}

/// The folders, scrolling in `inner`. Returns the picked one's rect and the part of the
/// list that is seen.
#[allow(clippy::too_many_arguments)]
fn rows(
    ui: &mut Ui,
    theme: &Theme,
    sizes: Sizes,
    ask: &mut NoteMove,
    folders: &[String],
    current: &str,
    inner: Rect,
    touch: bool,
) -> (Option<Rect>, Rect) {
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    let area = ScrollArea::vertical()
        .id_salt("nex-note-move-folders")
        .auto_shrink([false, false])
        .min_scrolled_height(0.0)
        .max_height(inner.height())
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    let out = area.show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut picked = None;
        for folder in folders {
            let rect = folder_row(ui, theme, sizes, ask, folder, folder == current, touch);
            if matches!(&ask.pick, Some(Pick::Folder(f)) if f == folder) {
                picked = Some(rect);
            }
        }
        picked
    });
    (out.inner, out.inner_rect)
}

/// One folder's row; `current` is the one the note is in.
fn folder_row(ui: &mut Ui, theme: &Theme, sizes: Sizes, ask: &mut NoteMove, folder: &str, current: bool, touch: bool) -> Rect {
    let sense = if current { Sense::hover() } else { Sense::click() };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), sizes.row), sense);
    let y = rect.center().y;
    if response.clicked() {
        ask.choose(Pick::Folder(folder.to_string()));
        // The keyboard goes down and the list is whole again.
        if touch {
            ask.typing = false;
        }
    }
    let picked = matches!(&ask.pick, Some(Pick::Folder(f)) if f == folder);

    let note = current.then(|| line(ui.painter(), "Current", FontId::proportional(sizes.small), dim(theme), f32::INFINITY));
    let room = rect.width() - 40.0 - note.as_ref().map_or(28.0, |n| n.size().x + 18.0);
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), bold(sizes.text), theme.text).size().x <= room;
    let label = if folder.is_empty() { "Notes (no folder)".to_string() } else { row_label(folder, fits) };

    // The folders above are dim; the last name stands out.
    let split = label.rfind(" / ").map_or(0, |i| i + 3);
    let (above, last) = label.split_at(split);
    let name = match (current, picked) {
        (true, _) => TextFormat::simple(FontId::proportional(sizes.text), dim(theme)),
        (false, true) => TextFormat::simple(bold(sizes.text), theme.text_bright),
        (false, false) => TextFormat::simple(FontId::proportional(sizes.text), theme.text),
    };
    let mut job = LayoutJob::default();
    job.append(above, 0.0, TextFormat::simple(FontId::proportional(sizes.text), dim(theme)));
    job.append(last, 0.0, name);
    job.wrap = TextWrapping::truncate_at_width(room);
    let galley = ui.painter().layout_job(job);
    let (cut, end) = (galley.elided || label != folder.replace('/', " / "), rect.left() + 40.0 + galley.size().x);

    if response.hovered() && !current && !picked {
        ui.painter().rect_filled(rect, sizes.radius, Color32::from_white_alpha(14));
    }
    let icon = match (current, picked) {
        (true, _) => dim(theme),
        (false, true) => theme.text_bright,
        (false, false) => theme.text,
    };
    icon_folder(ui.painter(), Rect::from_center_size(Pos2::new(rect.left() + 19.0, y), Vec2::new(16.0, 13.0)), icon);
    put_line(ui.painter(), rect.left() + 40.0, y, galley, theme.text);
    if let Some(note) = note {
        put_line(ui.painter(), end + 10.0, y, note, dim(theme));
    }
    if picked {
        tile::check(ui.painter(), Pos2::new(rect.right() - 20.0, y), 1.0, Stroke::new(1.8_f32, theme.text_bright), 1.0);
    }

    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, !current, picked, label.as_str()));
    if ask.reveal && picked {
        ui.scroll_to_rect(rect, None);
    }
    if !folder.is_empty() && cut {
        response.on_hover_text(folder.replace('/', " / "));
    }
    rect
}

/// The new folder's field, in its well at `rect`.
fn field(ui: &mut Ui, theme: &Theme, sizes: Sizes, ask: &mut NoteMove, rect: Rect) {
    let id = Id::new("nex-note-move-name");
    let y = rect.center().y;
    // The whole well takes a click, not only the text, which is over it.
    let well = ui.interact(rect, Id::new("nex-note-move-field"), Sense::click());

    let picked = ask.pick == Some(Pick::Field);
    let icon = if picked { theme.text_bright } else { dim(theme) };
    icon_folder_new(ui.painter(), Rect::from_center_size(Pos2::new(rect.left() + 23.0, y), Vec2::new(18.0, 15.0)), icon);

    let hint = ask.name.is_empty().then(|| line(ui.painter(), "a/b to nest", FontId::proportional(sizes.small), dim(theme), f32::INFINITY));
    let ticked = hint.is_none() && picked && ask.error.is_none();
    let room = match &hint {
        Some(hint) => hint.size().x + 8.0,
        None if ticked => 20.0,
        None => 0.0,
    };
    if let Some(hint) = hint {
        put_line(ui.painter(), rect.right() - 16.0 - hint.size().x, y, hint, dim(theme));
    } else if ticked {
        tile::check(ui.painter(), Pos2::new(rect.right() - 20.0, y), 1.0, Stroke::new(1.8_f32, theme.text_bright), 1.0);
    }

    if ask.typing {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let font = if picked { bold(sizes.text) } else { FontId::proportional(sizes.text) };
    let height = ui.fonts_mut(|f| f.row_height(&font));
    let text = Rect::from_x_y_ranges(rect.left() + 44.0..=rect.right() - 16.0 - room, y - height / 2.0..=y + height / 2.0);
    let edit = TextEdit::singleline(&mut ask.name)
        .id(id)
        .font(font)
        .text_color(theme.text_bright)
        .hint_text(RichText::new("New folder").color(dim(theme)))
        .frame(false)
        .margin(Margin::ZERO)
        .vertical_align(Align::Center)
        .desired_width(text.width());
    let edit = ui.new_child(UiBuilder::new().max_rect(text)).add(edit);
    if well.clicked() || edit.clicked() {
        ask.typing = true;
        if ask.named() {
            ask.choose(Pick::Field);
        }
    }
    if edit.changed() {
        ask.typed();
    }
}

/// A button's place to click, named `name` for those who can't see it.
fn button(ui: &mut Ui, rect: Rect, name: &str, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let response = ui.interact(rect, Id::new(("nex-note-move-button", name)), sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, name));
    response
}

/// Cancel and Move, side by side.
fn buttons(ui: &mut Ui, theme: &Theme, sizes: Sizes, ready: bool, at: &Places) -> Did {
    let cancel = button(ui, at.cancel, "Cancel", true);
    let confirm = button(ui, at.confirm, "Move", ready);
    let radius = at.cancel.height() / 2.0;
    let acting = if ready { glass::button(Some(theme.accent)) } else { glass::well() };
    // Both glasses before anything on them, so they share one backdrop capture.
    egui_glass::paint(ui.painter(), at.cancel, radius, &glass::button(None));
    egui_glass::paint(ui.painter(), at.confirm, radius, &acting);
    for (response, rect, enabled) in [(&cancel, at.cancel, true), (&confirm, at.confirm, ready)] {
        if !enabled {
            continue;
        }
        if response.is_pointer_button_down_on() {
            ui.painter().rect_filled(rect, radius, Color32::from_black_alpha(40));
        } else if response.hovered() {
            ui.painter().rect_filled(rect, radius, Color32::from_white_alpha(12));
        }
    }
    let plain = FontId::proportional(sizes.text);
    let (font, color) = if ready { (bold(sizes.text), Color32::WHITE) } else { (plain.clone(), dim(theme)) };
    ui.painter().text(at.cancel.center(), egui::Align2::CENTER_CENTER, "Cancel", plain, theme.text_bright);
    ui.painter().text(at.confirm.center(), egui::Align2::CENTER_CENTER, "Move", font, color);
    if cancel.clicked() {
        Did::Cancel
    } else if confirm.clicked() {
        Did::Move
    } else {
        Did::Nothing
    }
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

#[cfg(test)]
mod tests {
    use super::list_height;

    /// The sheet without its list, under a finger.
    const REST: f32 = 250.0;

    #[test]
    fn a_few_rows_fit_whole() {
        assert_eq!(list_height(3, 44.0, 844.0, REST), 3.0 * 44.0 + 8.0);
    }

    #[test]
    fn many_rows_are_capped_at_half_the_screen() {
        assert_eq!(list_height(40, 44.0, 844.0, REST), 422.0);
    }

    #[test]
    fn the_whole_dialog_fits_above_a_keyboard() {
        let list = list_height(40, 44.0, 470.0, REST);
        assert!(list + REST <= 470.0 - 24.0);
    }

    #[test]
    fn a_tiny_screen_still_gives_one_row() {
        assert_eq!(list_height(40, 44.0, 100.0, REST), 44.0 + 8.0);
    }
}
