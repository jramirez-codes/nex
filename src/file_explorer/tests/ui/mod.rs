//! Drives an explorer pane through egui with synthetic pointer events, finding widgets by
//! their accessibility labels, to check what menus and buttons actually do.
//!
//! `Harness` and the helpers the tests share are here (start with it); the tests are beside it:
//! `menus` (right-click menu, action bar), `drag`, `scroll` (wheel, swipe, fling, tap), `keys`,
//! `glass` (what's selected, a drop's target) and `floating` (the action bar and the
//! type-to-find pill over the listing).

mod drag;
mod floating;
mod glass;
mod keys;
mod menus;
mod scroll;

use std::path::PathBuf;

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::file_explorer::FileExplorer;
use crate::file_explorer::tests::fixture;
use crate::ui::theme::Theme;

/// An accent that isn't the default one, to see that the config's is used.
const OTHER_ACCENT: egui::Color32 = egui::Color32::from_rgb(200, 90, 20);

/// The fill of a drop target's glass where glass can't draw, as here (there is no GL).
fn drop_fill(accent: egui::Color32) -> egui::Color32 {
    accent.gamma_multiply(0.25 * 1.15)
}

/// Add `s`, or the shapes in it, to `out` in paint order.
fn flatten(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
    match s {
        egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
        s => out.push(s.clone()),
    }
}

pub(in crate::file_explorer) struct Harness {
    pub(in crate::file_explorer) ctx: egui::Context,
    pub(in crate::file_explorer) b: FileExplorer,
    theme: Theme,
    /// Labeled widgets and where they are. Accessibility updates only carry what changed,
    /// so this keeps every node seen, newest first.
    pub(in crate::file_explorer) nodes: Vec<(String, Rect)>,
    seen: std::collections::HashMap<u64, (String, Rect, u64)>,
    /// What the last frame drew, in paint order (nested shapes flattened).
    pub(in crate::file_explorer) shapes: Vec<egui::Shape>,
    /// How soon the last frame asked for the next one (zero: at once).
    repaint: std::time::Duration,
    time: f64,
    pass: u64,
    /// Modifier keys held down.
    pub(in crate::file_explorer) mods: Modifiers,
    /// The pane's width.
    pub(in crate::file_explorer) width: f32,
}

impl Harness {
    pub(in crate::file_explorer) fn new(dir: PathBuf) -> Self {
        Self::with(FileExplorer::new(dir), 800.0)
    }

    /// A harness around `b` in a pane `width` wide, after its first two frames (no input).
    pub(in crate::file_explorer) fn with(b: FileExplorer, width: f32) -> Self {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let theme = Theme::from_config(&crate::config::Config::default());
        let (nodes, seen, shapes) = (Vec::new(), Default::default(), Vec::new());
        let repaint = std::time::Duration::MAX;
        let mut h = Self { ctx, b, theme, nodes, seen, shapes, repaint, time: 0.0, pass: 0, mods: Modifiers::NONE, width };
        h.frame(vec![]);
        h.frame(vec![]);
        h
    }

    pub(in crate::file_explorer) fn frame(&mut self, events: Vec<Event>) {
        self.frame_after(0.05, events);
    }

    /// A frame `dt` seconds after the last one.
    fn frame_after(&mut self, dt: f64, events: Vec<Event>) {
        self.time += dt;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 600.0))),
            time: Some(self.time),
            modifiers: self.mods,
            events,
            ..Default::default()
        };
        let (b, theme) = (&mut self.b, &self.theme);
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                b.paint(ui, ui.painter(), rect, 1, theme);
            });
        });
        self.pass += 1;
        self.repaint = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap_or(std::time::Duration::MAX);
        self.shapes.clear();
        out.shapes.iter().for_each(|s| flatten(&s.shape, &mut self.shapes));
        if let Some(update) = out.platform_output.accesskit_update {
            for (id, node) in update.nodes {
                if let (Some(label), Some(r)) = (node.label(), node.bounds()) {
                    let r = Rect::from_min_max(Pos2::new(r.x0 as f32, r.y0 as f32), Pos2::new(r.x1 as f32, r.y1 as f32));
                    self.seen.insert(id.0, (label.to_string(), r, self.pass));
                }
            }
        }
        let mut nodes: Vec<_> = self.seen.values().cloned().collect();
        nodes.sort_by_key(|n| std::cmp::Reverse(n.2));
        self.nodes = nodes.into_iter().map(|(l, r, _)| (l, r)).collect();
    }

    pub(in crate::file_explorer) fn click_at(&mut self, at: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
        self.frame(vec![]);
    }

    /// Press and release in one frame, as a quick click often arrives.
    pub(in crate::file_explorer) fn quick_click_at(&mut self, at: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(true), press(false)]);
        self.frame(vec![]);
    }

    pub(in crate::file_explorer) fn find(&self, label: &str) -> Option<Rect> {
        self.nodes.iter().find(|(l, _)| l == label).map(|(_, r)| *r)
    }

    pub(in crate::file_explorer) fn click_label(&mut self, label: &str) {
        let r = self.find(label).unwrap_or_else(|| panic!("no “{label}” in {:?}", self.nodes.iter().map(|n| &n.0).collect::<Vec<_>>()));
        self.click_at(r.center(), PointerButton::Primary);
    }

    /// The center of row `i` of the list view.
    pub(in crate::file_explorer) fn row(&self, i: usize) -> Pos2 {
        Pos2::new(200.0, 30.0 + 4.0 + 24.0 * i as f32 + 12.0)
    }
}

/// The listing's layout as last painted: its rect, columns and item size.
fn layout_of(h: &Harness) -> (Rect, usize, Vec2) {
    let l = h.b.layout.expect("the first frames lay the listing out");
    (l.list, l.cols, l.item)
}

/// A folder with enough files to overflow the pane.
fn long_folder(name: &str) -> (PathBuf, Harness) {
    let dir = fixture(name);
    for i in 0..40 {
        std::fs::write(dir.join(format!("file{i:02}.txt")), "x").unwrap();
    }
    let h = Harness::new(dir.clone());
    (dir, h)
}

/// Run frames until scrolling (a smoothed wheel, a fling) has stopped.
fn settle(h: &mut Harness) {
    for _ in 0..120 {
        h.frame(vec![]);
    }
}

/// One finger at `pos`, with the pointer events a touch screen also sends.
fn touch(h: &mut Harness, phase: TouchPhase, pos: Pos2) {
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }];
    match phase {
        TouchPhase::Start => ev.extend([Event::PointerMoved(pos), button(true)]),
        TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
        _ => ev.extend([button(false), Event::PointerGone]),
    }
    h.frame(ev);
}

fn swipe(h: &mut Harness, from: Pos2, to: Pos2, steps: usize) {
    touch(h, TouchPhase::Start, from);
    for k in 1..=steps {
        touch(h, TouchPhase::Move, from + (to - from) * (k as f32 / steps as f32));
    }
    touch(h, TouchPhase::End, to);
}

/// Fling the listing down from the top; returns with the fling still going.
fn fling(h: &mut Harness) {
    let from = Pos2::new(200.0, 400.0);
    swipe(h, from, from - Vec2::new(0.0, 200.0), 4);
    h.frame(vec![]);
    assert!(h.b.scroll.pan.flinging(&h.ctx), "no fling");
}
