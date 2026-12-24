//! How the dialog looks: a glass sheet with the folders in a darker glass well, the new
//! folder's field under it in another, and the glass highlight on the pick.

use std::sync::Arc;

use egui::epaint::RectShape;
use egui::scroll_area::ScrollBarVisibility;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Color32, FontId, Galley, Id, Margin, Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, Vec2, WidgetInfo, WidgetType,
};
use egui_glass::Material;

use crate::app::workspace::panes::note_move::dialog::NoteMove;
use crate::app::workspace::panes::note_move::inks::{Ink, Inks};
use crate::app::workspace::panes::note_move::lens::Room;
use crate::app::workspace::panes::note_move::pick::Pick;
use crate::ui::icons::{icon_folder, icon_folder_new, tile};
use crate::ui::motion::glide::animations;
use crate::ui::overlays::sheet;
use crate::ui::surfaces::glass;
use crate::ui::surfaces::paint::bold;
use crate::ui::theme::Theme;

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
    /// Between the field and the buttons, for what is wrong with the name.
    gap: Rect,
    title: Pos2,
    group: Rect,
    field: Rect,
    cancel: Rect,
    confirm: Rect,
}

/// The height of the group of `rows` folders: all of them, up to half the screen and to
/// what leaves room for the `rest` of the sheet, but never less than one row. A list that
/// doesn't fit ends in the middle of a row, which shows that it goes on.
fn list_height(rows: usize, row: f32, screen: f32, rest: f32) -> f32 {
    let most = ((screen * 0.5).min(screen - rest - 24.0) - 8.0) / row;
    let shown = if rows as f32 <= most { rows as f32 } else { ((most - 0.5).floor() + 0.5).max(1.0) };
    shown * row + 8.0
}

/// One line of `text`, cut with an ellipsis at `width`.
fn line(p: &Painter, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    p.layout_job(job)
}

/// What is wrong with the name, whole, in as many lines as it takes: smaller when `room` has
/// too little height for them.
fn error_text(p: &Painter, error: &str, size: f32, color: Color32, room: Vec2) -> Arc<Galley> {
    let wrapped = |size: f32| p.layout(error.to_string(), FontId::proportional(size), color, room.x);
    [size, size - 1.0, size - 2.0].into_iter().map(wrapped).find(|g| g.size().y <= room.y).unwrap_or_else(|| wrapped(size - 3.0))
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
    // Room for two lines of what is wrong with the name, so that nothing moves when it shows.
    let gap = 2.0 * ui.fonts_mut(|f| f.row_height(&FontId::proportional(sizes.small))) + 8.0;
    let below = 12.0 + pill + gap + pill;
    let screen = ui.ctx().content_rect().height();
    let list = list_height(rows, sizes.row, screen, above + below + 2.0 * MARGIN);
    let (whole, _) = ui.allocate_exact_size(Vec2::new(width, above + list + below), Sense::hover());
    let group = Rect::from_min_size(Pos2::new(whole.left(), whole.top() + above), Vec2::new(width, list));
    let field = Rect::from_min_size(Pos2::new(whole.left(), group.bottom() + 12.0), Vec2::new(width, pill));
    let button = Vec2::new((width - 12.0) / 2.0, pill);
    let gap = Rect::from_min_size(field.left_bottom(), Vec2::new(width, gap));
    let cancel = Rect::from_min_size(gap.left_bottom(), button);
    let confirm = cancel.translate(Vec2::new(button.x + 12.0, 0.0));
    Places { whole, gap, title: Pos2::new(whole.left() + 14.0, whole.top() + 8.0), group, field, cancel, confirm }
}

/// The dialog's content. `folders` are those to pick from (empty: the notes folder's top), of
/// which `current` has the note and can't be picked. A click picks, in `ask`.
pub(super) fn show(ui: &mut Ui, theme: &Theme, ask: &mut NoteMove, folders: &[String], current: &str, touch: bool) -> Did {
    let sizes = Sizes::new(touch);
    let inks = Inks::new(theme);
    let title = format!("Move “{}”", ask.title);
    let title = line(ui.painter(), &title, bold(sizes.title), inks.title, ui.available_width() - 28.0);
    let at = places(ui, sizes, title.size().y, folders.len());
    if title.elided {
        let over = Rect::from_min_size(at.title, title.size());
        ui.interact(over, Id::new("nex-note-move-title"), Sense::hover()).on_hover_text(ask.title.as_str());
    }

    // The title goes first: its text keeps the wells from sharing the sheet's backdrop capture.
    ui.painter().galley(at.title, title, inks.title);
    paint_glass(ui.painter(), at.group, sizes.radius + 4.0, &glass::well(), inks.title);
    paint_glass(ui.painter(), at.field, at.field.height() / 2.0, &glass::well(), inks.title);
    // The highlight's place in the paint order; where it goes is known once the rows are.
    let slot = ui.painter().add(Shape::Noop);

    let (row, viewport) = rows(ui, inks, sizes, ask, folders, current, at.group.shrink(4.0), touch);
    field(ui, inks, sizes, ask, at.field);

    let target = match ask.pick {
        Some(Pick::Field) => Some(at.field),
        Some(Pick::Folder(_)) => row,
        None => None,
    };
    let pick = target.and(ask.pick.as_ref());
    let room = Room { dialog: at.whole, list: viewport, field: at.field };
    if let Some((lit, clip)) = ask.lens.place(ui.ctx(), pick, target.unwrap_or(Rect::NOTHING), room) {
        // Its corners turn into the field's as it goes down to it.
        let down = (lit.center().y - at.group.bottom()) / (at.field.center().y - at.group.bottom());
        let radius = egui::lerp(sizes.radius..=at.field.height() / 2.0, down.clamp(0.0, 1.0));
        let color = if ask.error.is_some() { theme.red } else { theme.accent };
        let shape = highlight(ui.painter(), lit, radius, color, inks.title);
        ui.painter().with_clip_rect(clip).set(slot, shape);
    }
    ask.reveal = false;

    if let Some(error) = &ask.error {
        let galley = error_text(ui.painter(), error, sizes.small, inks.error, at.gap.shrink2(Vec2::new(14.0, 2.0)).size());
        put_line(ui.painter(), at.gap.left() + 14.0, at.gap.center().y, galley, inks.error);
    }
    buttons(ui, theme, inks, sizes, ask.ready(), &at)
}

/// Paint `mat` at `rect`, or its [`flat`] look where glass can't draw.
fn paint_glass(p: &Painter, rect: Rect, radius: f32, mat: &Material, edge: Color32) {
    if egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, rect, radius, mat);
    } else {
        p.add(flat(rect, radius, mat, edge));
    }
}

/// `mat` without glass: its tint, or the white in its body, and a hairline of `edge`. Not
/// egui_glass's own fallback, whose shadow would darken what is seen through it.
fn flat(rect: Rect, radius: f32, mat: &Material, edge: Color32) -> Shape {
    let fill = if mat.tint.a() > 0 { mat.tint } else { Color32::from_white_alpha((mat.body * 255.0) as u8) };
    let edge = Stroke::new(1.0_f32, edge.gamma_multiply(0.14));
    Shape::Rect(RectShape::new(rect, radius, fill, edge, StrokeKind::Inside))
}

/// The highlight at `lit`, in `color`.
fn highlight(p: &Painter, lit: Rect, radius: f32, color: Color32, edge: Color32) -> Shape {
    let mat = glass::pick(color);
    // `shape`, not `paint`: it never shares a capture, so it bends the well under it, tint included.
    if egui_glass::is_active(p.ctx()) { egui_glass::shape(p, lit, radius, &mat) } else { flat(lit, radius, &mat, edge) }
}

/// The folders, scrolling in `inner`. Returns the picked one's rect and the part of the
/// list that is seen.
#[allow(clippy::too_many_arguments)]
fn rows(
    ui: &mut Ui,
    inks: Inks,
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
        .animated(animations(ui.ctx()))
        .min_scrolled_height(0.0)
        .max_height(inner.height())
        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
    let out = area.show(&mut child, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut picked = None;
        for folder in folders {
            let rect = folder_row(ui, inks, sizes, ask, folder, folder == current, touch);
            if matches!(&ask.pick, Some(Pick::Folder(f)) if f == folder) {
                picked = Some(rect);
            }
        }
        picked
    });
    (out.inner, out.inner_rect)
}

/// One folder's row; `current` is the one the note is in.
fn folder_row(ui: &mut Ui, inks: Inks, sizes: Sizes, ask: &mut NoteMove, folder: &str, current: bool, touch: bool) -> Rect {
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

    let Ink { full, dim } = if picked { inks.pick } else { inks.well };

    let note = current.then(|| line(ui.painter(), "Current", FontId::proportional(sizes.small), dim, f32::INFINITY));
    let room = rect.width() - 40.0 - note.as_ref().map_or(28.0, |n| n.size().x + 18.0);
    // The folders above are dim; the last name stands out, and more so when it is picked.
    let job = |label: &str, picked: bool| {
        let (above, last) = label.split_at(label.rfind(" / ").map_or(0, |i| i + 3));
        let plain = FontId::proportional(sizes.text);
        let mut job = LayoutJob::default();
        job.append(above, 0.0, TextFormat::simple(plain.clone(), dim));
        job.append(last, 0.0, TextFormat::simple(if picked { bold(sizes.text) } else { plain }, if current { dim } else { full }));
        job
    };
    // Measured as if picked, so the cut doesn't change with the pick.
    let fits = |s: &str| ui.painter().layout_job(job(s, !current)).size().x <= room;
    let label = if folder.is_empty() { "Notes (no folder)".to_string() } else { row_label(folder, fits) };
    let mut job = job(&label, picked);
    job.wrap = TextWrapping::truncate_at_width(room);
    let galley = ui.painter().layout_job(job);
    let (cut, end) = (galley.elided || label != folder.replace('/', " / "), rect.left() + 40.0 + galley.size().x);

    if response.hovered() && !current && !picked {
        ui.painter().rect_filled(rect, sizes.radius, Color32::from_white_alpha(14));
    }
    let icon = Rect::from_center_size(Pos2::new(rect.left() + 19.0, y), Vec2::new(16.0, 13.0));
    icon_folder(ui.painter(), icon, if current { dim } else { full });
    put_line(ui.painter(), rect.left() + 40.0, y, galley, full);
    if let Some(note) = note {
        put_line(ui.painter(), end + 10.0, y, note, dim);
    }
    if picked {
        tile::check(ui.painter(), Pos2::new(rect.right() - 20.0, y), 1.0, Stroke::new(1.8_f32, full), 1.0);
    }

    response.widget_info(|| WidgetInfo::selected(WidgetType::RadioButton, !current, picked, label.as_str()));
    if ask.reveal && picked {
        // egui takes the margin past the list's edges as seen, and would leave the row cut by it.
        ui.scroll_to_rect(rect.expand2(Vec2::new(0.0, ui.visuals().clip_rect_margin)), None);
    }
    if !folder.is_empty() && cut {
        response.on_hover_text(folder.replace('/', " / "));
    }
    rect
}

/// The new folder's field, in its well at `rect`.
fn field(ui: &mut Ui, inks: Inks, sizes: Sizes, ask: &mut NoteMove, rect: Rect) {
    let id = Id::new("nex-note-move-name");
    let y = rect.center().y;
    // The whole well takes a click, not only the text, which is over it.
    let well = ui.interact(rect, Id::new("nex-note-move-field"), Sense::click());

    let picked = ask.pick == Some(Pick::Field);
    let Ink { full, dim } = match (picked, &ask.error) {
        (true, Some(_)) => inks.refused,
        (true, None) => inks.pick,
        (false, _) => inks.well,
    };
    let icon = Rect::from_center_size(Pos2::new(rect.left() + 23.0, y), Vec2::new(18.0, 15.0));
    icon_folder_new(ui.painter(), icon, if picked { full } else { dim });

    let hint = ask.name.is_empty().then(|| line(ui.painter(), "a/b to nest", FontId::proportional(sizes.small), dim, f32::INFINITY));
    let ticked = hint.is_none() && picked && ask.error.is_none();
    let room = match &hint {
        Some(hint) => hint.size().x + 8.0,
        None if ticked => 20.0,
        None => 0.0,
    };
    if let Some(hint) = hint {
        put_line(ui.painter(), rect.right() - 16.0 - hint.size().x, y, hint, dim);
    } else if ticked {
        tile::check(ui.painter(), Pos2::new(rect.right() - 20.0, y), 1.0, Stroke::new(1.8_f32, full), 1.0);
    }

    if ask.typing {
        ui.memory_mut(|m| m.request_focus(id));
    }
    let font = if picked { bold(sizes.text) } else { FontId::proportional(sizes.text) };
    let height = ui.fonts_mut(|f| f.row_height(&font));
    let text = Rect::from_x_y_ranges(rect.left() + 44.0..=rect.right() - 16.0 - room, y - height / 2.0..=y + height / 2.0);
    let before = ask.name.clone();
    ui.visuals_mut().text_cursor.stroke.color = full;
    let edit = TextEdit::singleline(&mut ask.name)
        .id(id)
        .font(font)
        .text_color(full)
        .hint_text(RichText::new("New folder").color(dim))
        .frame(false)
        .margin(Margin::ZERO)
        .vertical_align(Align::Center)
        .desired_width(text.width());
    let edit = ui.new_child(UiBuilder::new().max_rect(text)).add(edit);
    if well.clicked() || edit.clicked() {
        ask.typing = true;
        // Picked already, it keeps what is said of its name.
        if ask.named() && !picked {
            ask.choose(Pick::Field);
        }
    }
    // Not `changed()`, which a key that takes nothing out also sets.
    if ask.name != before {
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
fn buttons(ui: &mut Ui, theme: &Theme, inks: Inks, sizes: Sizes, ready: bool, at: &Places) -> Did {
    let cancel = button(ui, at.cancel, "Cancel", true);
    let confirm = button(ui, at.confirm, "Move", ready);
    let radius = at.cancel.height() / 2.0;
    let acting = if ready { glass::action(theme.accent, inks.sheet) } else { glass::well() };
    // Both glasses before anything on them, so they share one backdrop capture.
    paint_glass(ui.painter(), at.cancel, radius, &glass::button(), inks.title);
    paint_glass(ui.painter(), at.confirm, radius, &acting, inks.title);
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
    let (font, color) = if ready { (bold(sizes.text), Color32::WHITE) } else { (plain.clone(), inks.well.dim) };
    ui.painter().text(at.cancel.center(), egui::Align2::CENTER_CENTER, "Cancel", plain, inks.button);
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
    fn many_rows_stop_in_the_middle_of_one_by_half_the_screen() {
        assert_eq!(list_height(40, 44.0, 844.0, REST), 8.5 * 44.0 + 8.0);
        assert_eq!(list_height(10, 44.0, 896.0, REST), 10.0 * 44.0 + 8.0, "just fitting, they are whole");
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
