//! Tests that drive the whole `App` through egui frames. The helpers here are what they share:
//! [`TestApp`], an `App` with no window and no saved session and the frames it runs, and
//! [`TempDir`], a throwaway folder removed when the test ends.

use std::path::{Path, PathBuf};

use egui::{Event, FullOutput, Pos2, RawInput, Rect, Vec2};

use crate::app::App;
use crate::config::Config;
use crate::session::Session;

mod agents;
mod back;
mod drop;
mod explorer_refresh;
mod explorer_view;
mod git_diff;
mod gone_agent;
mod keyboard_button;
mod session;
mod sticky;
mod tab_scroll;
mod title_hold;
mod touch_scroll;

/// Seconds between the frames [`TestApp::frame`] runs.
pub(in crate::app) const STEP: f64 = 0.016;

/// The window size most tests use: a desktop window.
pub(in crate::app) const DESKTOP: Vec2 = Vec2::new(1200.0, 700.0);

/// An `App` with no window that doesn't restore (or save over) the user's session, the egui
/// context it runs in, and its clock. Each frame goes through `eframe::App::update`, as
/// eframe runs it.
pub(in crate::app) struct TestApp {
    pub(in crate::app) ctx: egui::Context,
    pub(in crate::app) app: App,
    /// The time of the last frame run, in seconds (the next [`TestApp::frame`] is [`STEP`] on).
    pub(in crate::app) t: f64,
    /// The window's size.
    pub(in crate::app) screen: Vec2,
}

impl TestApp {
    /// An app with config `cfg` in a window of size `screen`. No frame has run yet.
    pub(in crate::app) fn new(cfg: Config, screen: Vec2) -> Self {
        Self::restoring(cfg, None, screen)
    }

    /// As [`TestApp::new`], restoring `session` (if any) on its first frame, as `App::new`
    /// does with a session read at startup.
    pub(in crate::app) fn restoring(cfg: Config, session: Option<Session>, screen: Vec2) -> Self {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let args = crate::cli::Args { no_restore: true, ..Default::default() };
        let app = App::new(&cc, cfg, args, None, session, None);
        Self { ctx, app, t: 0.0, screen }
    }

    /// The window's rect.
    pub(in crate::app) fn screen_rect(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.screen)
    }

    /// The next frame's input: [`STEP`] after the last one (the clock moves on now), the
    /// window's rect, and `events`. Change it and pass it to [`TestApp::frame_with`].
    pub(in crate::app) fn input(&mut self, events: Vec<Event>) -> RawInput {
        self.t += STEP;
        RawInput { screen_rect: Some(self.screen_rect()), time: Some(self.t), events, ..Default::default() }
    }

    /// One frame with `events`, [`STEP`] after the last.
    pub(in crate::app) fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let input = self.input(events);
        self.frame_with(input)
    }

    /// One frame of exactly `input`. Its time, if it has one, becomes the clock's.
    pub(in crate::app) fn frame_with(&mut self, input: RawInput) -> FullOutput {
        if let Some(t) = input.time {
            self.t = t;
        }
        let app = &mut self.app;
        self.ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut eframe::Frame::_new_kittest()))
    }

    /// `n` frames with nothing happening.
    pub(in crate::app) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame(Vec::new());
        }
    }

    /// Runs `f` with the app and the context in an egui pass that isn't a frame of the app
    /// (for what needs a context, such as `App::new_tab`).
    pub(in crate::app) fn pass(&mut self, mut f: impl FnMut(&mut App, &egui::Context)) {
        let app = &mut self.app;
        let _ = self.ctx.run(RawInput::default(), |ctx| f(app, ctx));
    }
}

/// A new, empty folder in the system's temp folder, removed (with all in it) when dropped.
pub(in crate::app) struct TempDir(PathBuf);

impl TempDir {
    /// `nex-<tag>-<process id>-<n>`, `n` counting up so tests running at once each get their own.
    pub(in crate::app) fn new(tag: &str) -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("nex-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    pub(in crate::app) fn path(&self) -> &Path {
        &self.0
    }
}

impl std::ops::Deref for TempDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_temp_dir_is_new_and_empty_and_goes_when_dropped() {
    let a = TempDir::new("harness");
    let b = TempDir::new("harness");
    assert_ne!(a.path(), b.path());
    assert!(a.is_dir());
    assert_eq!(std::fs::read_dir(&*a).unwrap().count(), 0);
    std::fs::create_dir_all(a.join("inner")).unwrap();
    std::fs::write(a.join("inner/file"), "x").unwrap();
    let path = a.path().to_path_buf();
    drop(a);
    assert!(!path.exists());
}

#[test]
fn frames_step_the_clock_and_keep_the_window_size() {
    let mut s = TestApp::new(Config::default(), Vec2::new(420.0, 800.0));
    s.frames(2);
    assert!((s.t - 2.0 * STEP).abs() < 1e-9);
    assert_eq!(s.ctx.content_rect().size(), Vec2::new(420.0, 800.0));
    let mut input = s.input(Vec::new());
    input.time = Some(5.0);
    s.frame_with(input);
    assert_eq!(s.t, 5.0);
}

#[test]
fn a_pass_reaches_the_app_without_running_a_frame() {
    let mut s = TestApp::new(Config::default(), DESKTOP);
    s.frames(3);
    let tabs = s.app.tabs.len();
    s.pass(|app, ctx| app.new_tab(ctx, None, None));
    assert_eq!(s.app.tabs.len(), tabs + 1);
    assert!((s.t - 3.0 * STEP).abs() < 1e-9, "a pass isn't a frame");
}

// Until every test runs through `TestApp`: the two helpers it replaces.

/// An `App` with config `cfg` that doesn't restore (or save over) the user's session.
fn new_app(ctx: &egui::Context, cfg: Config) -> App {
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    App::new(&cc, cfg, crate::cli::Args { no_restore: true, ..Default::default() }, None, None, None)
}

/// One frame of `app` in a window `width` wide and 800 tall.
fn run(app: &mut App, ctx: &egui::Context, width: f32) {
    let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 800.0))), ..Default::default() };
    let _ = ctx.run(input, |ctx| {
        let mut frame = eframe::Frame::_new_kittest();
        eframe::App::update(app, ctx, &mut frame);
    });
}
