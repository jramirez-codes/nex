//! The Changes pane drawn and driven through egui, on a made-up repository. There is no GL
//! here, so glass draws its flat fallback.
//!
//! - `glass`: where the glass is, and what stays plain

mod glass;

use std::sync::Arc;

use egui::{Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Shape, Vec2};

use crate::git_diff::git::diff::{FileDiff, Hunk, Line, LineKind};
use crate::git_diff::git::status::{Change, FileChange, Snapshot, Status};
use crate::git_diff::{GitDiff, Sel};
use crate::jobs::Job;
use crate::ui::theme::Theme;

/// The pane's height.
const HEIGHT: f32 = 600.0;

/// A Changes pane in a window of its own. A new pane and each new selection start git in the
/// temp folder, as they do in the app, but what it answers is dropped: whatever file is selected
/// gets `diff` at once.
struct Harness {
    ctx: egui::Context,
    g: GitDiff,
    theme: Theme,
    /// What the last frame drew, in paint order (nested shapes flattened), with its clip.
    shapes: Vec<(Rect, Shape)>,
    time: f64,
    /// The last frame asked for another one at once.
    moving: bool,
    width: f32,
    height: f32,
    /// The diff every file has.
    diff: Result<FileDiff, String>,
}

impl Harness {
    /// A pane `width` wide with three staged and nine unstaged files, the first one selected.
    fn new(width: f32) -> Self {
        Self::with_height(width, HEIGHT)
    }

    fn with_height(width: f32, height: f32) -> Self {
        let ctx = egui::Context::default();
        let config = crate::config::Config::default();
        crate::render::fonts::install(&ctx, &config);
        let mut g = GitDiff::new(&ctx, std::env::temp_dir());
        let files = |staged: bool, n: usize| (0..n).map(|i| file(i, staged)).collect::<Vec<_>>();
        let snap =
            Snapshot { root: std::env::temp_dir(), branch: "main".into(), ahead: 0, behind: 0, staged: files(true, 3), unstaged: files(false, 9) };
        g.selected = snap.staged.first().map(Sel::of);
        g.status = Some(Arc::new(Status::Ready(snap)));
        let mut h =
            Self { ctx, g, theme: Theme::from_config(&config), shapes: Vec::new(), time: 0.0, moving: false, width, height, diff: Ok(diff()) };
        h.settle();
        h
    }

    /// A frame a sixtieth of a second after the last one.
    fn frame(&mut self, events: Vec<Event>) {
        self.time += 1.0 / 60.0;
        // The jobs a click or a new pane started would bring in this folder's real status.
        (self.g.status_job, self.g.diff_job) = (Job::new(), Job::new());
        if self.g.diff.as_ref().map(|(sel, _)| sel) != self.g.selected.as_ref() {
            self.g.diff = self.g.selected.clone().map(|sel| (sel, Arc::new(self.diff.clone())));
            self.g.diff_gen += 1;
            self.g.diff_scroll.set(0.0);
        }
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, self.height))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (g, theme) = (&mut self.g, &self.theme);
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let (painter, rect) = (ui.painter(), ui.max_rect());
                g.paint_with(super::PaintArgs { ui, painter, rect, pane: 1, focused: true, corner: 0, theme, code_size: 13.0 });
            });
        });
        self.moving = out.viewport_output.values().any(|v| v.repaint_delay.is_zero());
        self.shapes.clear();
        out.shapes.iter().for_each(|s| flatten(s.clip_rect, &s.shape, &mut self.shapes));
    }

    /// Give every file `diff`, the selected one too.
    fn show(&mut self, diff: Result<FileDiff, String>) {
        self.diff = diff;
        self.g.diff = None;
        self.frame(vec![]);
    }

    /// Frames until every glide has landed: two in a row that ask for no other.
    fn settle(&mut self) {
        let mut still = 0;
        for _ in 0..120 {
            self.frame(vec![]);
            still = if self.moving { 0 } else { still + 1 };
            if still == 2 {
                return;
            }
        }
        panic!("still moving after two seconds");
    }

    fn click(&mut self, at: Pos2) {
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![press(true)]);
        self.frame(vec![press(false)]);
    }

    /// Turn the wheel over `at`: `dy` points, down the content when negative.
    fn wheel(&mut self, at: Pos2, dy: f32) {
        let wheel = Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, dy), modifiers: Modifiers::NONE };
        self.frame(vec![Event::PointerMoved(at), wheel]);
    }

    fn key(&mut self, key: Key) {
        self.g.key(key, Modifiers::NONE);
        self.frame(vec![]);
    }
}

fn flatten(clip: Rect, s: &Shape, out: &mut Vec<(Rect, Shape)>) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| flatten(clip, s, out)),
        s => out.push((clip, s.clone())),
    }
}

fn file(i: usize, staged: bool) -> FileChange {
    let change = [Change::Modified, Change::Added, Change::Deleted, Change::Untracked][i % 4];
    FileChange { path: format!("src/file{i}.rs"), orig: None, change, staged, counts: Some((12, 3)) }
}

/// Five hunks of thirty lines: context, removed and added ones in turn.
fn diff() -> FileDiff {
    let line = |k: u32| Line {
        kind: [LineKind::Context, LineKind::Removed, LineKind::Added][k as usize % 3],
        old_no: Some(k + 1),
        new_no: Some(k + 1),
        text: format!("let total{k} = {k};"),
        emphasis: Vec::new(),
        syntax: Vec::new(),
        no_newline: false,
    };
    let hunk = |h: u32| Hunk {
        old_start: h * 100 + 1,
        old_len: 30,
        new_start: h * 100 + 1,
        new_len: 30,
        context: String::new(),
        lines: (0..30).map(|k| line(h * 100 + k)).collect(),
        colored: true,
    };
    FileDiff { hunks: (0..5).map(hunk).collect(), ..Default::default() }
}
