//! The connect screen's card, drawn as a focused pane over the whole window: the form, the
//! new host's fingerprint, the Paste callout, and acting on what was tapped.

use egui::epaint::{ClippedShape, Shadow};
use egui::layers::ShapeIdx;
use egui::{Align, Align2, Color32, FontId, Id, Layout, Painter, Pos2, Rangef, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2};
use egui_glass::Material;

use crate::app::connect::model::{FINGERPRINT_COMMAND, Step};
use crate::app::connect::{Connect, DrawnCard};
use crate::app::header_height;
use crate::app::workspace::draw::{PANE_RADIUS, header_glyph_rect, header_title};
use crate::config::Config;
use crate::ui::alert::{self, BLUE};
use crate::ui::backdrop::Backdrop;
use crate::ui::paint::{self, bold};
use crate::ui::theme::{ERROR, HAIRLINE, Theme, white_alpha};
use crate::ui::{dog, glide};

/// The card's width at most, and the room kept either side of it on a narrow screen.
const COLUMN: f32 = 380.0;
const GUTTER: f32 = 20.0;
/// A field row's height, its text size, and how far its label sits from the card's edge.
const ROW: f32 = 52.0;
const FONT: f32 = 16.0;
const INSET: f32 = 16.0;
const LABEL_WIDTH: f32 = 92.0;
/// The card's body under its header: the pane content's inset, 16 at the sides so text lines
/// up with the rows' labels.
const BODY: egui::Margin = egui::Margin { left: 16, right: 16, top: 12, bottom: 16 };
/// The alert's touch-sized button height (times the screen's scale).
const BUTTON: f32 = 42.0;
/// The header dog's side: the glyph's 13pt plus the margin around the dog in its square.
const DOG: f32 = 17.0;

impl Connect {
    /// Draw the screen over the whole window, and act on what was tapped. `sidebar` is mobile
    /// mode (the sidebar tab bar): the panes' taller headers and touch-sized buttons.
    pub(super) fn draw(&mut self, ctx: &egui::Context, theme: &Theme, cfg: &Config) {
        let (key_days, sidebar) = (cfg.device_key_days, cfg.sidebar());
        if std::mem::take(&mut self.auto) {
            self.start(ctx, key_days);
        }
        let content = ctx.content_rect();
        let now = ctx.input(|i| i.time);
        let since = now - *self.shown_at.get_or_insert(now);
        let dog_t = if glide::animations(ctx) { (since as f32).min(dog::INTRO) } else { dog::INTRO };
        if dog_t < dog::INTRO {
            ctx.request_repaint();
        }
        let scale = if sidebar { 1.15 } else { 1.0 };
        let mut action = None;
        let backdrop = Backdrop::get(ctx);
        let window_fill = theme.window_fill(backdrop);
        // The card is a focused pane, so it is that pane's glass over the wallpaper.
        let glass = backdrop.wallpaper.then(|| paint::pane_material(cfg.background, cfg.background_opacity, backdrop.blurred, 1.0));
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(window_fill)).show(ctx, |ui| {
            // Where the panel reaches under a status bar or notch, the card starts below it.
            let safe_top = (content.top() - ui.max_rect().top()).max(0.0);
            // Scrolls when the keyboard leaves too little room for the whole card.
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                let span = card_span(content);
                let top = ui.max_rect().top() + safe_top + (content.height() * 0.09).clamp(28.0, 96.0);
                let column = Rect::from_min_size(Pos2::new(span.min, top), Vec2::new(span.span(), 0.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(column).layout(Layout::top_down(Align::Min)), |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let trust = match &self.step {
                        Step::Trust(fingerprint) => Some(fingerprint.clone()),
                        _ => None,
                    };
                    let title = if trust.is_some() { "Trust This Server?" } else { "Connect to Your Server" };
                    let (a, card, dog, body) = pane_card(ui, theme, glass, sidebar, title, dog_t, |ui| match trust {
                        Some(fingerprint) => self.trust_view(ui, theme, &fingerprint, scale),
                        None => self.form_view(ui, theme, self.step == Step::Connecting, scale),
                    });
                    action = a;
                    self.drawn = Some(DrawnCard { card, dog, title, body });
                    ui.add_space(32.0);
                });
            });
        });
        match action {
            Some(ConnectAction::Connect) => self.start(ctx, key_days),
            Some(ConnectAction::Trust(fingerprint)) => {
                self.trusted = Some(fingerprint);
                self.step = Step::Form;
                self.start(ctx, key_days);
            }
            Some(ConnectAction::Cancel) => self.step = Step::Form,
            Some(ConnectAction::Paste(field)) => {
                self.paste_menu = None;
                if let Some(text) = crate::platform::clipboard_text() {
                    let id = field_id(field);
                    paste_into(ctx, id, self.value(field), &text);
                    ctx.memory_mut(|m| m.request_focus(id));
                }
            }
            None => {}
        }
    }

    fn value(&mut self, field: Field) -> &mut String {
        match field {
            Field::Server => &mut self.host_field,
            Field::User => &mut self.user,
            Field::Port => &mut self.port,
            Field::Password => &mut self.password,
        }
    }

    /// The card's body: a line on what connecting means, the fields, the Connect button and a
    /// note.
    fn form_view(&mut self, ui: &mut Ui, theme: &Theme, busy: bool, scale: f32) -> Option<ConnectAction> {
        note(ui, "Every tab is a shell on your server. Nothing runs on this device.", theme.text_bright.gamma_multiply(0.62), Align::Min);
        ui.add_space(8.0);
        let mut fields = vec![(Field::Server, "Server", "home.example.com"), (Field::User, "User", "required"), (Field::Port, "Port", "22")];
        if self.needs_password {
            fields.push((Field::Password, "Password", "required"));
        }
        let (rows, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW * fields.len() as f32), Sense::hover());
        // On the card's own fill, edge to edge of it.
        let rows = rows.expand2(Vec2::new(BODY.leftf(), 0.0));
        let mut action = None;
        let mut submit = false;
        for (i, &(field, label, hint)) in fields.iter().enumerate() {
            let row = Rect::from_min_size(rows.min + Vec2::new(0.0, ROW * i as f32), Vec2::new(rows.width(), ROW));
            if i > 0 {
                // Up to the card's border, not over it.
                ui.painter().hline(Rangef::new(row.left() + INSET, row.right() - 1.0), row.top(), Stroke::new(1.0_f32, HAIRLINE));
            }
            let (row_action, entered) = self.field_row(ui, theme, row, field, label, hint, busy);
            action = action.or(row_action);
            submit |= entered;
        }
        if let Some((message, error)) = &self.message {
            ui.add_space(8.0);
            note(ui, message, if *error { ERROR } else { theme.text_bright.gamma_multiply(0.62) }, Align::Min);
        }
        ui.add_space(16.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), BUTTON * scale), Sense::hover());
        if busy {
            alert::busy_button(ui, rect, "Connecting…", scale);
        } else if alert::button(ui, rect, "Connect", true, scale, theme) {
            submit = true;
        }
        ui.add_space(14.0);
        let footer = if self.needs_password {
            "Your password is used once, to add this device's key to the server. After that, nex signs in with the key."
        } else {
            "nex signs in with this device's own key. The first time, it asks for your password once to set the key up."
        };
        note(ui, footer, theme.text_bright.gamma_multiply(0.42), Align::Center);
        if submit && !busy {
            action = action.or(Some(ConnectAction::Connect));
        }
        action
    }

    /// One row of the group: its label, and a borderless field filling the rest. A long
    /// press (or right click) offers Paste above it, where egui has no clipboard of its own.
    #[allow(clippy::too_many_arguments)]
    fn field_row(
        &mut self,
        ui: &mut Ui,
        theme: &Theme,
        row: Rect,
        field: Field,
        label: &str,
        hint: &str,
        busy: bool,
    ) -> (Option<ConnectAction>, bool) {
        let id = field_id(field);
        ui.painter().text(Pos2::new(row.left() + INSET, row.center().y), Align2::LEFT_CENTER, label, FontId::proportional(FONT), theme.text_bright);
        let edit_rect = Rect::from_min_max(Pos2::new(row.left() + INSET + LABEL_WIDTH, row.top()), Pos2::new(row.right() - INSET, row.bottom()));
        let secret = field == Field::Password;
        let edit = egui::TextEdit::singleline(self.value(field))
            .id(id)
            .frame(false)
            .font(FontId::proportional(FONT))
            .text_color(theme.text_bright)
            .hint_text(RichText::new(hint).color(theme.text_bright.gamma_multiply(0.32)))
            .password(secret)
            .interactive(!busy)
            .vertical_align(Align::Center)
            .desired_width(edit_rect.width())
            .margin(Vec2::ZERO);
        let response = ui
            .scope(|ui| {
                ui.visuals_mut().selection.bg_fill = BLUE.gamma_multiply(0.45);
                ui.visuals_mut().text_cursor.stroke = Stroke::new(2.0_f32, BLUE);
                ui.put(edit_rect, edit)
            })
            .inner;
        // A tap on the label focuses its field, as in a settings list.
        let label_hit = ui.interact(Rect::from_min_max(row.min, Pos2::new(edit_rect.left(), row.bottom())), id.with("label"), Sense::click());
        if label_hit.clicked() && !busy {
            response.request_focus();
        }
        let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if crate::platform::SOFT_KEYBOARD && !busy && (response.long_touched() || response.secondary_clicked()) {
            self.paste_menu = Some(field);
        }
        let mut action = None;
        if self.paste_menu == Some(field) {
            match paste_pill(ui, row) {
                Pill::Tapped => action = Some(ConnectAction::Paste(field)),
                Pill::Dismissed => self.paste_menu = None,
                Pill::Open => {}
            }
        }
        (action, entered)
    }

    /// The card's body for a host seen for the first time: its fingerprint, to compare before
    /// trusting it, and how to see it on the host.
    fn trust_view(&mut self, ui: &mut Ui, theme: &Theme, fingerprint: &str, scale: f32) -> Option<ConnectAction> {
        let host = self.host_field.trim();
        let subtitle = format!("This is the first connection to {host}. Check that this key is your server's before you trust it.");
        note(ui, &subtitle, theme.text_bright.gamma_multiply(0.62), Align::Min);
        ui.add_space(14.0);
        alert::recessed(ui, |ui| {
            ui.label(RichText::new("KEY FINGERPRINT").font(bold(11.0)).color(theme.text_bright.gamma_multiply(0.45)));
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(fingerprint).font(FontId::monospace(14.0)).color(theme.text_bright)).wrap());
        });
        ui.add_space(12.0);
        ui.label(RichText::new("To see it on the server:").size(13.0).color(theme.text_bright.gamma_multiply(0.55)));
        ui.add_space(6.0);
        alert::recessed(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(FINGERPRINT_COMMAND).font(FontId::monospace(12.5)).color(theme.text_bright.gamma_multiply(0.85)))
                    .wrap(),
            );
        });
        ui.add_space(18.0);
        // As the alert lays out two buttons: the secondary one left, the primary one right.
        let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), BUTTON * scale), Sense::hover());
        let w = (row.width() - 8.0) / 2.0;
        let cancel = Rect::from_min_size(row.min, Vec2::new(w, row.height()));
        let trust = Rect::from_min_size(Pos2::new(row.right() - w, row.top()), Vec2::new(w, row.height()));
        let mut action = None;
        if alert::button(ui, cancel, "Cancel", false, scale, theme) {
            action = Some(ConnectAction::Cancel);
        }
        if alert::button(ui, trust, "Trust and Connect", true, scale, theme) {
            action = Some(ConnectAction::Trust(fingerprint.to_string()));
        }
        action
    }
}

/// What a tap on the screen asks for.
enum ConnectAction {
    Connect,
    Trust(String),
    Cancel,
    Paste(Field),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Field {
    Server,
    User,
    Port,
    Password,
}

fn field_id(field: Field) -> Id {
    Id::new(("connect-field", field))
}

/// The card's left and right edges: centered in the safe area `content`, a column wide at
/// most, with a gutter either side on a narrow screen.
fn card_span(content: Rect) -> Rangef {
    let width = COLUMN.min(content.width() - 2.0 * GUTTER).max(0.0);
    Rangef::new(content.center().x - width / 2.0, content.center().x + width / 2.0)
}

/// The screen's card, across `ui`'s width: a focused pane's card and header (the nex dog,
/// `dog_t` seconds into its intro, where a pane's glyph goes, and `title`), a hairline under
/// the header, and `body` inside the pane content's inset. The card grows to fit the body,
/// which is laid out first and painted over it. Returns the body's result, the card and the dog.
fn pane_card<R>(
    ui: &mut Ui,
    theme: &Theme,
    glass: Option<Material>,
    sidebar: bool,
    title: &str,
    dog_t: f32,
    body: impl FnOnce(&mut Ui) -> R,
) -> (R, Rect, Rect, Vec<ClippedShape>) {
    let under = ui.painter().add(Shape::Noop);
    let (header, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), header_height(sidebar)), Sense::hover());
    let font = if sidebar { 15.0 } else { 13.5 };
    let dog = dog_rect(header);
    dog::paint(ui.painter(), dog, dog_t, (theme.card, 0.0));
    header_title(ui.painter(), header, title, theme.text_bright, header.right() - 20.0, font);
    ui.painter().hline(header.x_range().shrink(1.0), header.bottom(), Stroke::new(1.0_f32, HAIRLINE));
    let body_start = ui.painter().add(Shape::Noop);
    let inner = egui::Frame::new().inner_margin(BODY).show(ui, |ui| {
        ui.set_width(ui.available_width());
        body(ui)
    });
    // A copy of what the body painted (galleys and meshes are shared, so it's cheap).
    let body = ui.ctx().graphics(|g| match g.get(ui.layer_id()) {
        Some(list) => list.all_entries().skip(body_start.0 + 1).filter(|s| !matches!(s.shape, Shape::Noop)).cloned().collect(),
        None => Vec::new(),
    });
    let card = Rect::from_min_max(header.min, Pos2::new(header.right(), inner.response.rect.bottom()));
    paint_under(ui, under, |p| match &glass {
        Some(mat) => paint::pane_glass(p, card, PANE_RADIUS, mat, None),
        None => paint::card(p, card, PANE_RADIUS, theme.card, 1.0, None),
    });
    (inner.inner, card, dog, body)
}

/// The header dog: centered on the glyph's place, a little larger than the 13pt glyph since
/// its square includes the coat's stroke, and short of the title (which doesn't move).
fn dog_rect(header: Rect) -> Rect {
    let glyph = header_glyph_rect(header);
    Rect::from_center_size(glyph.center(), Vec2::splat(DOG))
}

/// Paint with `paint` where the `Shape::Noop` at `at` was added, under everything painted
/// since: for a card sized by the content drawn on it.
fn paint_under(ui: &Ui, at: ShapeIdx, paint: impl FnOnce(&Painter)) {
    let p = ui.painter();
    let start = p.add(Shape::Noop);
    paint(p);
    let end = p.add(Shape::Noop);
    ui.ctx().graphics_mut(|g| {
        let list = g.entry(p.layer_id());
        let mut shapes = Vec::new();
        for i in start.0 + 1..end.0 {
            list.mutate_shape(ShapeIdx(i), |s| shapes.push(std::mem::replace(&mut s.shape, Shape::Noop)));
        }
        list.set(at, p.clip_rect(), Shape::Vec(shapes));
    });
}

/// Wrapped text across the column, aligned as asked.
fn note(ui: &mut Ui, text: &str, color: Color32, align: Align) {
    let width = ui.available_width();
    ui.allocate_ui_with_layout(Vec2::new(width, 0.0), Layout::top_down(align), |ui| {
        let size = if align == Align::Center { 14.0 } else { 13.5 };
        ui.add(egui::Label::new(RichText::new(text).size(size).color(color)).wrap_mode(egui::TextWrapMode::Wrap).halign(align));
    });
}

enum Pill {
    Open,
    Tapped,
    /// A tap somewhere else.
    Dismissed,
}

/// The dark "Paste" callout above a field, as iOS shows on a long press.
fn paste_pill(ui: &mut Ui, row: Rect) -> Pill {
    let size = Vec2::new(84.0, 38.0);
    let at = Pos2::new(row.left() + INSET + LABEL_WIDTH + size.x / 2.0, row.top() - size.y / 2.0 - 4.0);
    let rect = Rect::from_center_size(at, size);
    let area = egui::Area::new(Id::new("connect-paste")).order(egui::Order::Foreground).fixed_pos(rect.min).show(ui.ctx(), |ui| {
        let (r, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        p.add(Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(120) }.as_shape(r, 10));
        let fill = if resp.is_pointer_button_down_on() { Color32::from_gray(70) } else { Color32::from_gray(52) };
        p.rect_filled(r, 10, fill);
        p.rect_stroke(r, 10, Stroke::new(1.0_f32, white_alpha(24)), StrokeKind::Inside);
        p.text(r.center(), Align2::CENTER_CENTER, "Paste", FontId::proportional(15.0), Color32::WHITE);
        resp.clicked()
    });
    if area.inner {
        return Pill::Tapped;
    }
    let tapped_elsewhere = ui.input(|i| i.pointer.any_pressed())
        && !area.response.contains_pointer()
        && !ui.input(|i| i.pointer.any_down() && i.pointer.press_start_time().is_some_and(|t| i.time - t > 0.3));
    if tapped_elsewhere { Pill::Dismissed } else { Pill::Open }
}

/// Put `text` in `value` at the field's cursor (over its selection), as one line, and move
/// the cursor past it.
fn paste_into(ctx: &egui::Context, id: Id, value: &mut String, text: &str) {
    let text: String = text.trim().chars().filter(|c| *c != '\n' && *c != '\r').collect();
    let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let len = value.chars().count();
    let range = state.cursor.char_range().map_or(len..len, |r| r.as_sorted_char_range());
    let byte = |chars: usize| value.char_indices().nth(chars).map_or(value.len(), |(b, _)| b);
    let (start, end) = (byte(range.start.min(len)), byte(range.end.min(len)));
    value.replace_range(start..end, &text);
    let at = range.start.min(len) + text.chars().count();
    state.cursor.set_char_range(Some(egui::text_selection::CCursorRange::one(egui::text::CCursor::new(at))));
    state.store(ctx, id);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_centered_in_the_safe_area() {
        let span = |l, r| {
            let s = card_span(Rect::from_min_max(Pos2::new(l, 40.0), Pos2::new(r, 800.0)));
            (s.min, s.max)
        };
        assert_eq!(span(0.0, 1000.0), (310.0, 690.0), "a column wide at most");
        // A phone in landscape, its notch on the left: a gutter either side of the safe area.
        assert_eq!(span(30.0, 390.0), (50.0, 370.0));
        assert_eq!(span(0.0, 30.0), (15.0, 15.0), "never inside out");
    }
}
