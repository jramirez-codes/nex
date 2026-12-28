//! A real egui context to show an editor in, a frame at a time, and what each frame painted.

use egui::{Event, Id, Modifiers, PointerButton, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::project_notes::editor::tests::NONE;
use crate::project_notes::editor::{Editor, EditorArgs};
use crate::ui::theme::Theme;

/// The editor alone in a window, and what it is shown with.
pub(in crate::project_notes::editor) struct Rig {
    pub(in crate::project_notes::editor) ctx: egui::Context,
    pub(in crate::project_notes::editor) time: f64,
    pub(in crate::project_notes::editor) width: f32,
    pub(in crate::project_notes::editor) focused: bool,
    pub(super) edited: bool,
    /// The zoom the editor is shown at.
    pub(in crate::project_notes::editor) zoom: f32,
    /// The pane is used by finger.
    pub(in crate::project_notes::editor) touch: bool,
    /// Ctrl is armed on the phone's keyboard button.
    pub(in crate::project_notes::editor) ctrl: bool,
    pub(in crate::project_notes::editor) theme: Theme,
    /// Something drawn over the editor (a menu, a dialog) that takes the pointer there.
    pub(in crate::project_notes::editor) cover: Option<Rect>,
    /// How often the edit menu was asked for.
    pub(in crate::project_notes::editor) menus: usize,
    /// The text the last frame painted, and where.
    pub(in crate::project_notes::editor) painted: Vec<(Pos2, std::sync::Arc<egui::Galley>)>,
    /// The rects the last frame painted.
    pub(in crate::project_notes::editor) rects: Vec<egui::Rect>,
    /// The circles the last frame painted: centre and radius.
    pub(super) circles: Vec<(Pos2, f32)>,
    /// The same rects with their fills.
    pub(super) filled: Vec<(egui::Rect, egui::Color32)>,
    /// A dialog is open over the window.
    pub(super) dialog: bool,
    /// The editor is shown with animations on.
    pub(super) animate: bool,
    /// The last frame's recoloured text: the colour, and what it is clipped to.
    pub(super) tinted: Vec<(egui::Color32, Rect)>,
    /// Everything put on the clipboard so far.
    pub(in crate::project_notes::editor) copied: Vec<String>,
    /// Everything a Run button handed out so far.
    pub(in crate::project_notes::editor) ran: Vec<String>,
    /// The Reading bar is drawn over the editor while it reads, as the note pane does.
    pub(in crate::project_notes::editor) bar: bool,
    /// The modifier keys held.
    pub(in crate::project_notes::editor) modifiers: Modifiers,
    /// The cursor the last frame asked for.
    pub(in crate::project_notes::editor) cursor: egui::CursorIcon,
    /// Every link opened so far.
    pub(in crate::project_notes::editor) opened: Vec<String>,
}

impl Rig {
    pub(in crate::project_notes::editor) fn new() -> Rig {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        Rig {
            ctx,
            time: 0.0,
            width: 800.0,
            focused: true,
            edited: false,
            zoom: 1.0,
            touch: false,
            ctrl: false,
            theme: Theme::from_config(&crate::config::Config::default()),
            cover: None,
            menus: 0,
            painted: Vec::new(),
            rects: Vec::new(),
            circles: Vec::new(),
            filled: Vec::new(),
            animate: false,
            dialog: false,
            tinted: Vec::new(),
            copied: Vec::new(),
            ran: Vec::new(),
            bar: false,
            modifiers: NONE,
            cursor: egui::CursorIcon::Default,
            opened: Vec::new(),
        }
    }

    /// One frame of `e`; the text it painted.
    pub(in crate::project_notes::editor) fn frame(&mut self, e: &mut Editor, events: Vec<Event>) -> Vec<String> {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 600.0))),
            time: Some(self.time),
            events,
            modifiers: self.modifiers,
            ..Default::default()
        };
        let (focused, zoom, touch, bar, animate, ctrl) = (self.focused, self.zoom, self.touch, self.bar, self.animate, self.ctrl);
        let (mut changed, mut menus, mut opened) = (false, 0, Vec::new());
        let (theme, cover, dialog) = (&self.theme, self.cover, self.dialog);
        let out = self.ctx.run(input, |ctx| {
            if dialog {
                egui::Modal::new(Id::new("dialog")).show(ctx, |ui| ui.label("Sure?"));
            }
            if let Some(r) = cover {
                egui::Area::new(Id::new("cover")).order(egui::Order::Foreground).fixed_pos(r.min).show(ctx, |ui| {
                    ui.allocate_exact_size(r.size(), egui::Sense::click());
                });
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                let args = EditorArgs { id: Id::new("editor"), theme, focused, animate, zoom, touch, ctrl };
                let out = e.show(ui, ui.painter(), rect, args);
                assert!(!out.blinks);
                changed |= out.changed;
                menus += usize::from(out.menu.is_some());
                opened.extend(out.open);
                self.ran.extend(out.run);
                if let Some(state) = e.reading().filter(|_| bar)
                    && let Some(cmd) = crate::project_notes::editor::reading::bar::show(ui, ui.painter(), rect, Id::new("bar"), state, None)
                {
                    e.reading_command(cmd);
                }
            });
        });
        self.edited |= changed;
        self.menus += menus;
        self.opened.append(&mut opened);
        self.cursor = out.platform_output.cursor_icon;
        let mut texts = Vec::new();
        self.rects.clear();
        self.circles.clear();
        self.filled.clear();
        self.painted = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.pos, t.galley.clone())),
                _ => None,
            })
            .collect();
        self.tinted = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => t.override_text_color.map(|c| (c, s.clip_rect)),
                _ => None,
            })
            .collect();
        for s in &out.shapes {
            collect(&s.shape, &mut texts);
            collect_rects(&s.shape, &mut self.rects);
            collect_circles(&s.shape, &mut self.circles);
            collect_filled(&s.shape, &mut self.filled);
        }
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = c {
                self.copied.push(text.clone());
            }
        }
        texts
    }

    /// A finger at `pos` in `phase`, as egui-winit sends it: a touch with the pointer.
    pub(in crate::project_notes::editor) fn touch(&mut self, e: &mut Editor, phase: TouchPhase, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
        let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }];
        match phase {
            TouchPhase::Start => ev.extend([Event::PointerMoved(pos), button(true)]),
            TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
            _ => ev.extend([button(false), Event::PointerGone]),
        }
        self.frame(e, ev);
    }

    /// Frames until the buttons have been where they are long enough to take a press.
    pub(in crate::project_notes::editor) fn calm(&mut self, e: &mut Editor) {
        for _ in 0..8 {
            self.frame(e, vec![]);
        }
    }

    pub(in crate::project_notes::editor) fn click(&mut self, e: &mut Editor, at: Pos2) {
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: NONE };
        for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            self.frame(e, events);
        }
    }
}

fn collect_rects(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
    match shape {
        egui::Shape::Rect(r) => out.push(r.rect),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_rects(s, out)),
        _ => {}
    }
}

fn collect_circles(shape: &egui::Shape, out: &mut Vec<(Pos2, f32)>) {
    match shape {
        egui::Shape::Circle(c) => out.push((c.center, c.radius)),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_circles(s, out)),
        _ => {}
    }
}

fn collect_filled(shape: &egui::Shape, out: &mut Vec<(egui::Rect, egui::Color32)>) {
    match shape {
        egui::Shape::Rect(r) => out.push((r.rect, r.fill)),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_filled(s, out)),
        _ => {}
    }
}

fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}
