//! Whole-frame tests of the pane area: blink scheduling, and what a frame reuses from the
//! last one.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use egui::{Color32, Vec2, ViewportId};

use crate::app::App;
use crate::app::actions::Action;
use crate::app::tests::TestApp;
use crate::app::workspace::draw::frame::BLINK_INTERVAL;
use crate::config::Config;
use crate::pane::{Axis, PaneId};

/// One frame, `time` seconds in, in a window that has the keyboard focus or not.
/// Returns how long the app is content to sleep before its next frame.
fn frame(s: &mut TestApp, time: f64, focused: bool) -> Duration {
    let mut input = s.input(Vec::new());
    input.time = Some(time);
    input.focused = focused;
    s.frame_with(input).viewport_output[&ViewportId::ROOT].repaint_delay
}

/// The longest the app would sleep over two seconds of frames, once the animations of
/// its first seconds are over.
fn longest_sleep(s: &mut TestApp, focused: bool) -> Duration {
    s.app.timers.last_proc_poll = std::time::Instant::now() + Duration::from_secs(3600);
    let frames = |from: f64| (0..40).map(move |i| from + f64::from(i) * 0.05);
    for time in frames(0.0) {
        frame(s, time, focused);
    }
    frames(2.0).map(|time| frame(s, time, focused)).max().unwrap()
}

/// A frame at each blink is scheduled only while something blinks: the focused
/// terminal's blinking cursor, in a focused window. Otherwise the window sleeps longer.
#[test]
fn blink_frames_are_scheduled_only_for_a_blinking_cursor_in_a_focused_window() {
    let a_blink = BLINK_INTERVAL + Duration::from_millis(1);

    let window = Vec2::new(1000.0, 800.0);
    let mut blinking = TestApp::new(Config::default(), window);
    assert!(longest_sleep(&mut blinking, true) <= a_blink, "a blinking cursor needs a frame at every blink");
    assert!(longest_sleep(&mut blinking, false) > a_blink, "nothing blinks in an unfocused window");

    let mut steady = TestApp::new(Config { cursor_blink: false, ..Config::default() }, window);
    assert!(longest_sleep(&mut steady, true) > a_blink, "a steady cursor needs no frames");
}

/// The frame's lists go back to `App` when it is drawn, and the next frame fills the
/// same allocations.
#[test]
fn frames_reuse_the_pane_lists() {
    let mut s = TestApp::new(Config::default(), Vec2::new(1000.0, 800.0));
    frame(&mut s, 0.0, true);
    let lists = |app: &App| (app.frame.draw_bufs.rects.as_ptr(), app.frame.draw_bufs.views.as_ptr());
    let first = lists(&s.app);
    assert_eq!(s.app.frame.draw_bufs.rects.len(), 1, "the one pane's rect, kept after the frame");
    assert_eq!(s.app.frame.draw_bufs.views.len(), 1);
    for i in 1..10 {
        frame(&mut s, f64::from(i) * 0.05, true);
        assert_eq!(lists(&s.app), first, "frame {i} allocated new lists");
    }
}

/// Whether any mesh of `shapes` has a vertex of `color`.
fn paints(shapes: &[egui::epaint::ClippedShape], color: Color32) -> bool {
    fn has(s: &egui::Shape, color: Color32) -> bool {
        match s {
            egui::Shape::Mesh(m) => m.vertices.iter().any(|v| v.color == color),
            egui::Shape::Vec(v) => v.iter().any(|s| has(s, color)),
            _ => false,
        }
    }
    shapes.iter().any(|c| has(&c.shape, color))
}

/// A frame at `time` as `frame` makes it, with what it drew.
fn output(s: &mut TestApp, time: f64, focused: bool) -> Vec<egui::epaint::ClippedShape> {
    let mut input = s.input(Vec::new());
    input.time = Some(time);
    input.focused = focused;
    s.frame_with(input).shapes
}

/// The window after its first two seconds of animations, with the shell not typing (a
/// cursor stops blinking for a moment after input).
fn settled() -> (TestApp, PaneId) {
    let mut s = TestApp::new(Config::default(), Vec2::new(1000.0, 800.0));
    for i in 0..40 {
        frame(&mut s, f64::from(i) * 0.05, true);
    }
    let id = s.terminals()[0];
    let t = s.app.panes.terminal_mut(id).unwrap();
    t.last_input = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
    (s, id)
}

/// The first shape of the pane's cached list (its backgrounds mesh) and the terminal's
/// generation. The shell may print while a test runs, which rebuilds the list for good
/// reason, so a test compares frames only if the generation held still.
fn cached(s: &TestApp, id: PaneId) -> (std::sync::Arc<egui::Mesh>, u64) {
    let t = s.app.panes.terminal(id).unwrap();
    let egui::Shape::Mesh(m) = t.shapes().swap_remove(0) else { panic!("the first cached shape is not a mesh") };
    (m, t.generation)
}

#[test]
fn a_blink_reuses_the_cached_shapes() {
    let (mut s, id) = settled();
    let cfg = Config::default();
    let cursor = cfg.cursor_color.gamma_multiply(cfg.background_opacity.max(0.85));
    let step = BLINK_INTERVAL.as_secs_f64();
    let mut compared = false;
    for k in 0..20 {
        // Two blink intervals per round, so `on` stays at a blink-on time.
        let on = 2.5 + f64::from(k) * 2.0 * step;
        let shown = output(&mut s, on, true);
        let (first, gen_on) = cached(&s, id);
        let hidden = output(&mut s, on + step, true);
        let (second, gen_off) = cached(&s, id);
        assert!(paints(&shown, cursor), "no cursor on the blink-on frame");
        assert!(!paints(&hidden, cursor), "a cursor on the blink-off frame");
        if gen_on == gen_off {
            assert!(std::sync::Arc::ptr_eq(&first, &second), "the blink rebuilt the pane's shapes");
            compared = true;
            break;
        }
    }
    assert!(compared, "the terminal kept changing");
}

#[test]
fn focus_changes_reuse_the_cached_shapes() {
    let (mut s, id) = settled();
    let mut compared = false;
    for k in 0..20 {
        let at = 2.5 + f64::from(k) * 0.2;
        output(&mut s, at, true);
        let (first, gen_a) = cached(&s, id);
        output(&mut s, at + 0.05, false);
        let (second, gen_b) = cached(&s, id);
        if gen_a == gen_b {
            assert!(std::sync::Arc::ptr_eq(&first, &second), "losing the window's focus rebuilt the pane's shapes");
            compared = true;
            break;
        }
    }
    assert!(compared, "the terminal kept changing");
}

/// While cards glide, each pane's moved meshes are written into the buffers of two
/// frames before: with the default tab animation the tab switch keeps a copy of every
/// frame's shapes until the next one, so last frame's buffers are still held.
#[test]
fn moving_panes_draw_from_kept_buffers() {
    // A command that prints nothing, so only the text written below changes the panes.
    let cfg = Config { command: Some("sleep 1000".into()), ..Config::default() };
    let mut s = TestApp::new(cfg, Vec2::new(1000.0, 800.0));
    for i in 0..40 {
        frame(&mut s, f64::from(i) * 0.05, true);
    }
    assert_ne!(s.app.cfg.tab_animation, crate::config::TabAnimation::None, "the default lets a tab switch start");
    assert!(s.app.frame.moved.is_empty(), "nothing moves in a settled window");
    s.app.pending.push(Action::Split(Axis::Horizontal));
    type Buffers = Vec<Vec<(*const egui::epaint::Vertex, usize, usize)>>;
    // Each moving pane's buffers, frame by frame.
    let mut seen: Vec<HashMap<PaneId, Buffers>> = Vec::new();
    for i in 1..=12 {
        // The same text in every pane every frame, so their meshes have vertices to move.
        for id in s.terminals() {
            let t = s.app.panes.terminal_mut(id).unwrap();
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            parser.advance(&mut *t.term.lock(), b"\x1b[2J\x1b[Hsome text\r\nmore text");
            t.generation += 1;
        }
        frame(&mut s, 2.0 + f64::from(i) * 0.016, true);
        seen.push(s.app.frame.moved.iter().map(|(id, m)| (*id, m.buffers())).collect());
    }
    // A buffer written again keeps its allocation, unless it had to grow (then its
    // vertices move, which isn't a new buffer). A new buffer each frame would fail this.
    let mut compared = 0;
    for w in seen.windows(2) {
        for (id, before) in &w[0] {
            let Some(after) = w[1].get(id) else { continue };
            for (set_before, set_after) in before.iter().zip(after) {
                for (&(ptr, _, cap), &(ptr_after, len_after, _)) in set_before.iter().zip(set_after) {
                    if cap > 0 && len_after <= cap {
                        assert_eq!(ptr, ptr_after, "pane {id:?} allocated a new buffer: {seen:?}");
                        compared += 1;
                    }
                }
            }
        }
    }
    assert!(compared > 0, "no pane moved for long enough to reuse its buffers: {seen:?}");
    frame(&mut s, 4.5, true);
    frame(&mut s, 4.6, true);
    assert!(s.app.frame.moved.is_empty(), "the animation is over");
}

/// The cursor's background is painted before the pane's glyphs (a neighbour's glyph that
/// spills into the cell stays visible over the block), its inverted glyph after them.
#[test]
fn the_block_cursor_goes_under_the_panes_glyphs() {
    let (mut s, id) = settled();
    let cfg = Config::default();
    let cursor = cfg.cursor_color.gamma_multiply(cfg.background_opacity.max(0.85));
    let step = BLINK_INTERVAL.as_secs_f64();
    for k in 0..20 {
        let on = 2.5 + f64::from(k) * 2.0 * step;
        let shown = output(&mut s, on, true);
        let t = s.app.panes.terminal(id).unwrap();
        let cached = t.shapes();
        let Some(cell) = s.app.frame.cursors.get(&id).cloned().flatten() else { continue };
        // The body's glyph mesh: the second shape of the body.
        let egui::Shape::Mesh(glyphs) = &cell.body(&cached)[1] else { panic!("no glyph mesh") };
        let at = |f: &dyn Fn(&egui::Shape) -> bool| shown.iter().position(|c| f(&c.shape));
        let glyphs_at = at(&|sh| matches!(sh, egui::Shape::Mesh(m) if std::sync::Arc::ptr_eq(m, glyphs)));
        let cursor_at = at(&|sh| matches!(sh, egui::Shape::Mesh(m) if m.vertices.iter().any(|v| v.color == cursor)));
        if let (Some(g), Some(c)) = (glyphs_at, cursor_at) {
            assert!(c < g, "the cursor's background is painted over the pane's glyphs");
            return;
        }
    }
    panic!("never saw the block cursor and the pane's glyphs in one frame");
}
