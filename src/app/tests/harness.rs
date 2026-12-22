//! Tests that drive the whole `App` through egui frames. The helpers here are what they share:
//! [`TestApp`], an `App` with no window and no saved session, the frames it runs and the
//! input it's sent (taps, swipes, clicks, drags, actions), [`btn`], and [`TempDir`], a
//! throwaway folder removed when the test ends.

use std::path::{Path, PathBuf};

use egui::{Event, FullOutput, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::app::App;
use crate::app::actions::Action;
use crate::config::Config;
use crate::pane::PaneId;
use crate::session::Session;

mod agent_selection;
mod agents;
mod attention;
mod back;
mod backdrop;
mod drop;
mod edit_menu;
mod explorer_refresh;
mod explorer_view;
mod follow_focus;
mod git_diff;
mod gone_agent;
mod idle;
mod keyboard_button;
mod links;
mod note_panes;
mod project_notes;
mod reading;
mod session;
mod sticky;
mod tab_scroll;
mod title_hold;
mod touch_scroll;

/// Seconds between the frames [`TestApp::frame`] runs.
pub(in crate::app) const STEP: f64 = 0.016;

/// The window size most tests use: a desktop window.
pub(in crate::app) const DESKTOP: Vec2 = Vec2::new(1200.0, 700.0);

/// The frames most tests run to let the window settle.
pub(in crate::app) const SETTLE: usize = 40;

/// The primary mouse button pressed or released at `pos`.
pub(in crate::app) fn btn(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() }
}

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
    /// Where the (hidden) mouse cursor sits: sway moves the pointer back there when a finger
    /// lifts, in the same frame as the release.
    pub(in crate::app) mouse: Option<Pos2>,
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
        Self { ctx, app, t: 0.0, screen, mouse: None }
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

    /// Frames, run by `frame`, until the process poll's read (it runs on its own thread) is
    /// in and applied; panics if it takes more than a few seconds.
    pub(in crate::app) fn finish_proc_poll_with(&mut self, mut frame: impl FnMut(&mut Self)) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while self.app.timers.proc_reads.running() {
            assert!(std::time::Instant::now() < deadline, "the process read never came in");
            std::thread::sleep(std::time::Duration::from_millis(2));
            frame(self);
        }
        // The read's thread wakes the window after sending; a result taken before that wake
        // would leave it to land in a later frame, as a repaint nothing else asked for.
        if !self.app.timers.proc_reads.thread_ended() {
            while !self.app.timers.proc_reads.thread_ended() {
                assert!(std::time::Instant::now() < deadline, "the process read's thread never ended");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            frame(self);
        }
    }

    /// [`finish_proc_poll_with`](Self::finish_proc_poll_with) in plain frames.
    pub(in crate::app) fn finish_proc_poll(&mut self) {
        self.finish_proc_poll_with(|win| win.frames(1));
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

    /// An app with `cfg` in a `screen`-sized window, after [`SETTLE`] frames, with `tabs` tabs
    /// (the rest opened with `App::new_tab`), the last showing, after [`SETTLE`] frames more.
    pub(in crate::app) fn with_tabs(cfg: Config, screen: Vec2, tabs: usize) -> Self {
        let mut s = Self::new(cfg, screen);
        s.frames(SETTLE);
        s.open_tabs(tabs.saturating_sub(1));
        s.frames(SETTLE);
        s
    }

    /// Open `n` more tabs with `App::new_tab`.
    pub(in crate::app) fn open_tabs(&mut self, n: usize) {
        let ctx = self.ctx.clone();
        for _ in 0..n {
            self.app.new_tab(&ctx, None, None);
        }
    }

    /// One frame with touch `id` at `pos` in `phase`; for id 0 also the pointer events
    /// egui-winit sends with it, and after a lift the pointer moved back to `mouse`, if set.
    pub(in crate::app) fn touch(&mut self, id: u64, phase: TouchPhase, pos: Pos2) {
        let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None }];
        if id == 0 {
            match phase {
                TouchPhase::Start => {
                    ev.push(Event::PointerMoved(pos));
                    ev.push(btn(pos, true));
                }
                TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
                _ => {
                    ev.push(btn(pos, false));
                    ev.push(Event::PointerGone);
                    if let Some(m) = self.mouse {
                        ev.push(Event::PointerMoved(m));
                    }
                }
            }
        }
        self.frame(ev);
    }

    /// Put a finger down at `from`, move it to `to` over `steps` frames and lift it.
    pub(in crate::app) fn swipe(&mut self, from: Pos2, to: Pos2, steps: usize) {
        self.touch(0, TouchPhase::Start, from);
        for k in 1..=steps {
            self.touch(0, TouchPhase::Move, from + (to - from) * (k as f32 / steps as f32));
        }
        self.touch(0, TouchPhase::End, to);
    }

    /// A finger down and straight up at `p`, then a frame.
    pub(in crate::app) fn tap(&mut self, p: Pos2) {
        self.touch(0, TouchPhase::Start, p);
        self.touch(0, TouchPhase::End, p);
        self.frames(1);
    }

    /// A mouse press at `pos` and its release in the next frame.
    pub(in crate::app) fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos), btn(pos, true)]);
        self.frame(vec![btn(pos, false), Event::PointerGone]);
    }

    /// Press the mouse at `from`, hold it still for `hold` frames, move it to `to` over
    /// `steps` frames and release.
    pub(in crate::app) fn drag(&mut self, from: Pos2, to: Pos2, steps: usize, hold: usize) {
        self.frame(vec![Event::PointerMoved(from), btn(from, true)]);
        self.frames(hold);
        for k in 1..=steps {
            self.frame(vec![Event::PointerMoved(from + (to - from) * (k as f32 / steps as f32))]);
        }
        self.frame(vec![btn(to, false)]);
    }

    /// Queue action `a` and run 2 frames.
    pub(in crate::app) fn act(&mut self, a: Action) {
        self.app.pending.push(a);
        self.frames(2);
    }

    /// `n` frames, the first with `events`, each through `raw_input_hook` as eframe does.
    /// Returns the events the first frame's hook left for egui.
    pub(in crate::app) fn frames_hooked(&mut self, n: usize, mut events: Vec<Event>) -> Vec<Event> {
        let mut left = Vec::new();
        for i in 0..n {
            let mut input = self.input(std::mem::take(&mut events));
            eframe::App::raw_input_hook(&mut self.app, &self.ctx, &mut input);
            if i == 0 {
                left = input.events.clone();
            }
            self.frame_with(input);
        }
        left
    }

    /// Every tab's terminal panes.
    pub(in crate::app) fn terminals(&self) -> Vec<PaneId> {
        self.app.tabs.iter().flat_map(|t| t.root.panes()).filter(|id| self.app.panes.is_terminal(*id)).collect()
    }

    /// The terminals among the shown cards.
    pub(in crate::app) fn shown_terminals(&self) -> Vec<PaneId> {
        self.app.frame.card_rects.iter().map(|(id, _)| *id).filter(|id| self.app.panes.is_terminal(*id)).collect()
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

#[test]
fn touch_and_tap_reach_the_app_as_egui_winit_sends_them() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, rect) = s.app.frame.term_rects[0];
    s.tap(rect.center());
    assert_eq!(s.app.focused_pane(), Some(id));
    let mouse = Pos2::new(30.0, 40.0);
    s.mouse = Some(mouse);
    s.touch(0, TouchPhase::End, rect.center());
    assert_eq!(s.ctx.input(|i| i.pointer.latest_pos()), Some(mouse));
}

#[test]
fn config_warnings_show_as_a_toast_at_launch() {
    let mut s = TestApp::new(Config::default(), DESKTOP);
    s.frames(1);
    assert!(s.app.chrome.toast.is_none(), "a clean config shows nothing");
    let cfg = Config::parse("copy-on-select = flase\n", "config");
    assert_eq!(cfg.warnings, ["config:1: invalid copy-on-select `flase` (true, false or clipboard)"]);
    let mut s = TestApp::new(cfg, DESKTOP);
    // A slow start: the first frame comes 30 s after egui's clock started. The toast's own
    // clock starts there, so it's still up near the end of its time on screen.
    let mut input = s.input(Vec::new());
    input.time = Some(30.0);
    s.frame_with(input);
    assert!(s.app.chrome.toast.is_some());
    s.frames((4.5 / STEP) as usize);
    assert!(s.app.chrome.toast.is_some(), "the toast's time starts at the first frame");
    s.frames((1.0 / STEP) as usize);
    assert!(s.app.chrome.toast.is_none(), "and it goes after its time");
}

#[test]
fn config_warnings_show_on_the_connect_screen() {
    // A thin client (Android, `--remote`) shows the connect screen, not the workspace, first.
    let mut s = TestApp::new(Config::parse("glass = maybe\n", "config"), Vec2::new(420.0, 800.0));
    s.app.connect.active = true;
    s.frames(10);
    assert!(s.app.tabs.is_empty(), "still on the connect screen");
    assert!(s.app.chrome.toast.is_some(), "the warning is up");
    // Painted there: it runs its course and goes, as on the workspace.
    s.frames((6.0 / STEP) as usize);
    assert!(s.app.tabs.is_empty());
    assert!(s.app.chrome.toast.is_none(), "the toast was painted and expired");
}
