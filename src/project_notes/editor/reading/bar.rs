//! The floating control bar over a note being read.

use egui::{Color32, CursorIcon, FontId, Id, Painter, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::project_notes::editor::reading::{RATES, ReadCommand, ReadingState};
use crate::ui::icons::{icon_close, icon_pause, icon_play};
use crate::ui::overlays::edit_menu::{HEIGHT, MOUSE_HEIGHT};
use crate::ui::surfaces::paint::{bold, glass_pill};
use crate::ui::theme::white_alpha;

const RADIUS: u8 = 12;
/// The label's font size for a finger, and for a mouse.
const FONT: f32 = 15.0;
const MOUSE_FONT: f32 = 13.0;
/// An icon's side for a finger, and for a mouse.
const ICON: f32 = 20.0;
const MOUSE_ICON: f32 = 16.0;
/// The room left and right of the speed.
const LABEL_PAD: f32 = 4.0;
/// The gap under the bar, and the least room beside it (both sides together).
const LIFT: f32 = 16.0;
const SIDES: f32 = 16.0;
/// The least gap to the phone's round button; the bar goes above it where they'd meet.
const CLEAR: f32 = 8.0;
/// The minus and plus: how long their strokes are, and how thick.
const SIGN: f32 = 10.0;
const SIGN_STROKE: f32 = 1.6;

/// Where the bar and its cells go.
struct Slots {
    bar: Rect,
    play: Option<Rect>,
    slower: Rect,
    label: Rect,
    faster: Rect,
    close: Rect,
}

/// The bar of `height` at the bottom of `area`, with a label cell `label_w` wide. Its buttons
/// are square.
fn slots(area: Rect, height: f32, label_w: f32, round: Option<Rect>) -> Slots {
    let buttons = if round.is_none() { 4.0 } else { 3.0 };
    let width = buttons * height + label_w;
    let left = (area.center().x - width / 2.0).round();
    let mut bottom = area.bottom() - LIFT;
    if let Some(r) = round.map(|r| r.expand(CLEAR))
        && left < r.right()
        && left + width > r.left()
    {
        bottom = bottom.min(r.top());
    }
    let min = egui::pos2(left, (bottom - height).round());
    let mut x = min.x;
    let mut cell = |w: f32| {
        let r = Rect::from_min_size(egui::pos2(x, min.y), Vec2::new(w, height));
        x += w;
        r
    };
    let play = round.is_none().then(|| cell(height));
    let (slower, label, faster, close) = (cell(height), cell(label_w), cell(height), cell(height));
    Slots { bar: Rect::from_min_size(min, Vec2::new(width, height)), play, slower, label, faster, close }
}

/// The label cell's width for the longest speed, and the label of `wpm`. Without room for the
/// whole bar, "wpm" is left out.
fn label(painter: &Painter, font: &FontId, area: Rect, height: f32, wpm: u32, round: Option<Rect>) -> (f32, String) {
    let width = |text: String| painter.layout_no_wrap(text, font.clone(), Color32::WHITE).size().x.ceil() + 2.0 * LABEL_PAD;
    let fastest = RATES[RATES.len() - 1];
    let full = width(format!("{fastest} wpm"));
    if slots(area, height, full, round).bar.width() > area.width() - SIDES {
        (width(fastest.to_string()), wpm.to_string())
    } else {
        (full, format!("{wpm} wpm"))
    }
}

/// One of the bar's buttons: its hover and press fill, and whether it was clicked. A disabled
/// one shows neither and is never clicked.
fn button(ui: &Ui, painter: &Painter, cell: Rect, id: Id, name: &'static str, enabled: bool) -> bool {
    let mut resp = ui.interact(cell, id, Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
    if !enabled {
        return false;
    }
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if resp.is_pointer_button_down_on() {
        painter.rect_filled(cell.shrink(3.0), 9.0, white_alpha(30));
    } else if resp.hovered() {
        painter.rect_filled(cell.shrink(3.0), 9.0, white_alpha(18));
    }
    resp.clicked()
}

/// A minus in the middle of `cell`, or a plus.
fn sign(painter: &Painter, cell: Rect, plus: bool, ink: Color32) {
    let (c, half) = (cell.center(), SIGN / 2.0);
    let stroke = Stroke::new(SIGN_STROKE, ink);
    painter.line_segment([c - Vec2::new(half, 0.0), c + Vec2::new(half, 0.0)], stroke);
    if plus {
        painter.line_segment([c - Vec2::new(0.0, half), c + Vec2::new(0.0, half)], stroke);
    }
}

/// Draw the bar for `state` at the bottom of `area` (the note's page), and return what was
/// clicked. `round` is where the phone's round button is: it plays and pauses, so the bar has
/// no button for that and keeps clear of it.
pub fn show(ui: &Ui, painter: &Painter, area: Rect, id: Id, state: ReadingState, round: Option<Rect>) -> Option<ReadCommand> {
    let touch = ui.ctx().input(|i| i.has_touch_screen());
    let (height, font, icon) = if touch { (HEIGHT, bold(FONT), ICON) } else { (MOUSE_HEIGHT, bold(MOUSE_FONT), MOUSE_ICON) };
    let (label_w, text) = label(painter, &font, area, height, state.wpm, round);
    let s = slots(area, height, label_w, round);
    let icon_in = |cell: Rect| Rect::from_center_size(cell.center(), Vec2::splat(icon));
    let hairline = |x: f32| painter.vline(x, s.bar.y_range().shrink(8.0), Stroke::new(1.0_f32, white_alpha(40)));

    // Under the buttons, so a click between them doesn't reach the text.
    ui.interact(s.bar, id, Sense::click());
    glass_pill(painter, s.bar, RADIUS);
    let mut command = None;

    if let Some(cell) = s.play {
        let (name, draw): (_, fn(&Painter, Rect, Color32)) = if state.playing { ("Pause", icon_pause) } else { ("Play", icon_play) };
        if button(ui, painter, cell, id.with("play"), name, true) {
            command = Some(ReadCommand::PlayPause);
        }
        draw(painter, icon_in(cell), Color32::WHITE);
        hairline(s.slower.left());
    }

    let speeds = [
        (s.slower, "slower", "Slower", false, state.wpm > RATES[0], ReadCommand::Slower),
        (s.faster, "faster", "Faster", true, state.wpm < RATES[RATES.len() - 1], ReadCommand::Faster),
    ];
    for (cell, key, name, plus, enabled, cmd) in speeds {
        if button(ui, painter, cell, id.with(key), name, enabled) {
            command = Some(cmd);
        }
        sign(painter, cell, plus, if enabled { Color32::WHITE } else { Color32::WHITE.gamma_multiply(0.35) });
    }
    painter.text(s.label.center(), egui::Align2::CENTER_CENTER, text, font, Color32::WHITE);

    hairline(s.close.left());
    if button(ui, painter, s.close, id.with("close"), "Close", true) {
        command = Some(ReadCommand::Stop);
    }
    icon_close(painter, icon_in(s.close), Color32::WHITE);

    painter.rect_stroke(s.bar, RADIUS, Stroke::new(1.0_f32, white_alpha(24)), StrokeKind::Inside);
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Pos2, pos2};

    const SCREEN: Rect = Rect { min: Pos2::new(0.0, 0.0), max: Pos2::new(400.0, 800.0) };

    /// A plain context (no glass), with the bold UI and icon families bound to the default fonts.
    fn plain_ctx() -> egui::Context {
        let mut defs = egui::FontDefinitions::default();
        let prop = defs.families[&egui::FontFamily::Proportional].clone();
        for family in [crate::ui::surfaces::paint::UI_BOLD, "icons"] {
            defs.families.insert(egui::FontFamily::Name(family.into()), prop.clone());
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(defs);
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    fn press(pos: Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }

    /// A bar over a widget that takes clicks and drags, as the note's text does.
    struct Bench {
        ctx: egui::Context,
        time: f64,
        area: Rect,
        wpm: u32,
        round: Option<Rect>,
        /// How often the widget under the bar was clicked or dragged.
        under: usize,
    }

    impl Bench {
        fn new(area_w: f32) -> Self {
            let area = Rect::from_min_size(pos2(10.0, 20.0), Vec2::new(area_w, 600.0));
            let mut bench = Self { ctx: plain_ctx(), time: 1.0, area, wpm: 250, round: None, under: 0 };
            bench.frame(vec![]);
            bench
        }

        /// Have the context take the screen for a touch screen.
        fn touch(&mut self) {
            let (device_id, id) = (egui::TouchDeviceId(0), egui::TouchId(0));
            let event = |phase| egui::Event::Touch { device_id, id, phase, pos: Pos2::ZERO, force: None };
            self.frame(vec![event(egui::TouchPhase::Start), event(egui::TouchPhase::End)]);
        }

        /// One frame with `events`: what the bar returned, and the frame's output.
        fn frame(&mut self, events: Vec<egui::Event>) -> (Option<ReadCommand>, egui::FullOutput) {
            self.time += 0.05;
            let input = egui::RawInput { screen_rect: Some(SCREEN), time: Some(self.time), events, ..Default::default() };
            let (area, round) = (self.area, self.round);
            let state = ReadingState { playing: true, wpm: self.wpm };
            let (mut command, mut under) = (None, false);
            let out = self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let below = ui.interact(area, Id::new("text"), Sense::click_and_drag());
                    under |= below.clicked() || below.drag_started();
                    command = show(ui, ui.painter(), area, Id::new("bar"), state, round);
                });
            });
            self.under += usize::from(under);
            (command, out)
        }

        /// A click at `at` and a few frames after it: every command returned on the way.
        fn click(&mut self, at: Pos2) -> Vec<ReadCommand> {
            let mut frames = vec![vec![egui::Event::PointerMoved(at)], vec![press(at, true)], vec![press(at, false)]];
            frames.extend([vec![], vec![], vec![]]);
            frames.into_iter().filter_map(|events| self.frame(events).0).collect()
        }

        /// The slots `show` uses, worked out the same way.
        fn slots(&self) -> Slots {
            let touch = self.ctx.input(|i| i.has_touch_screen());
            let (height, font) = if touch { (HEIGHT, bold(FONT)) } else { (MOUSE_HEIGHT, bold(MOUSE_FONT)) };
            let painter = self.ctx.layer_painter(egui::LayerId::background());
            let label_w = label(&painter, &font, self.area, height, self.wpm, self.round).0;
            slots(self.area, height, label_w, self.round)
        }

        /// The words the bar draws (its icons are glyphs too, and left out).
        fn texts(&mut self) -> Vec<String> {
            fn walk(shape: &egui::Shape, texts: &mut Vec<String>) {
                match shape {
                    egui::Shape::Text(t) => texts.push(t.galley.text().to_owned()),
                    egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, texts)),
                    _ => {}
                }
            }
            let out = self.frame(vec![]).1;
            let mut texts = Vec::new();
            out.shapes.iter().for_each(|c| walk(&c.shape, &mut texts));
            texts.retain(|t| t.is_ascii());
            texts
        }
    }

    #[test]
    fn each_button_returns_its_command() {
        let mut b = Bench::new(360.0);
        let s = b.slots();
        let play = s.play.expect("a play cell").center();
        assert_eq!(b.click(play), [ReadCommand::PlayPause]);
        assert_eq!(b.click(s.slower.center()), [ReadCommand::Slower]);
        assert_eq!(b.click(s.faster.center()), [ReadCommand::Faster]);
        assert_eq!(b.click(s.close.center()), [ReadCommand::Stop]);
        assert!(b.click(s.label.center()).is_empty());
        assert!(b.click(pos2(40.0, 100.0)).is_empty());
    }

    #[test]
    fn without_play_the_bar_is_narrower_and_still_centred() {
        let mut b = Bench::new(360.0);
        let with = b.slots();
        b.round = Some(Rect::from_min_size(pos2(500.0, 560.0), Vec2::splat(44.0)));
        b.frame(vec![]);
        let without = b.slots();
        assert!(without.play.is_none());
        assert_eq!(without.bar.width(), with.bar.width() - MOUSE_HEIGHT);
        assert!((without.bar.center().x - b.area.center().x).abs() <= 0.5);
        assert_eq!(without.bar.bottom(), b.area.bottom() - LIFT);
        assert_eq!(b.click(without.slower.center()), [ReadCommand::Slower]);
    }

    #[test]
    fn the_ends_of_the_speeds_take_no_click() {
        let mut b = Bench::new(360.0);
        b.wpm = 150;
        let s = b.slots();
        assert!(b.click(s.slower.center()).is_empty());
        assert_eq!(b.click(s.faster.center()), [ReadCommand::Faster]);
        b.wpm = 700;
        assert!(b.click(s.faster.center()).is_empty());
        assert_eq!(b.click(s.slower.center()), [ReadCommand::Slower]);
    }

    #[test]
    fn it_fits_the_area_and_drops_wpm_when_narrow() {
        let mut b = Bench::new(360.0);
        b.touch();
        let s = b.slots();
        assert_eq!(s.bar.height(), HEIGHT);
        assert!(b.area.contains_rect(s.bar));
        assert_eq!(b.texts(), ["250 wpm"]);

        let mut b = Bench::new(180.0);
        assert!(b.area.contains_rect(b.slots().bar));
        assert_eq!(b.texts(), ["250"]);
    }

    #[test]
    fn it_goes_above_the_round_button_where_they_would_meet() {
        // The right half of a phone's window, with the button in its corner.
        let mut b = Bench::new(188.0);
        let round = Rect::from_min_size(pos2(b.area.right() - 56.0, b.area.bottom() - 56.0), Vec2::splat(44.0));
        b.round = Some(round);
        b.touch();
        let s = b.slots();
        assert!(!s.bar.intersects(round), "{:?} {round:?}", s.bar);
        assert!(b.area.contains_rect(s.bar));
        assert_eq!(b.click(s.close.center()), [ReadCommand::Stop]);

        // Room beside it: it stays down.
        let mut b = Bench::new(376.0);
        b.round = Some(Rect::from_min_size(pos2(b.area.right() - 56.0, b.area.bottom() - 56.0), Vec2::splat(44.0)));
        b.touch();
        assert_eq!(b.slots().bar.bottom(), b.area.bottom() - LIFT);
    }

    #[test]
    fn the_width_is_the_same_at_every_speed() {
        let mut b = Bench::new(360.0);
        b.wpm = 150;
        let slow = b.slots().bar;
        b.wpm = 700;
        assert_eq!(b.slots().bar, slow);
    }

    #[test]
    fn a_click_on_the_bar_does_not_reach_what_is_under_it() {
        let mut b = Bench::new(360.0);
        let s = b.slots();
        for at in [s.label.center(), s.slower.center(), s.bar.left_top() + Vec2::splat(1.0)] {
            b.click(at);
        }
        assert_eq!(b.under, 0);
        b.click(pos2(40.0, 100.0));
        assert_eq!(b.under, 1, "the widget under the bar does take clicks");
    }
}
