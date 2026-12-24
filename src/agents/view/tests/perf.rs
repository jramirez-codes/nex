//! What the pane saves frame to frame, pinned: the breathing badges' repaints (`pulse`).

use std::time::Duration;

use super::frame::{context, with_status};
use super::*;
use crate::agents::view::paint;
use crate::agents::view::paint::titles::Titles;
use crate::agents::view::rows::Rows;
use crate::agents::view::state::pulse::{self, Pulse, STEP};
use egui::Painter;

/// Paints `pane` showing `agents` in an 800×600 window at `time`, with the window `focused` or
/// not: the shapes drawn and how soon egui was asked for the next frame.
pub(super) fn frame_at(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: f64, focused: bool) -> (Vec<String>, Duration) {
    let theme = Theme::from_config(&crate::config::Config::default());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
        time: Some(time),
        focused,
        ..Default::default()
    };
    let viewing = Viewing::default();
    let out = ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(
                ui,
                ui.painter(),
                rect,
                PaintArgs {
                    pane: 1,
                    focused: true,
                    c: &theme,
                    agents,
                    traffic: &Traffic::default(),
                    notes: &[],
                    viewing: &viewing,
                    project_notes: &crate::project_notes::Library::new(),
                    open_note: None,
                },
            );
        });
    });
    let shapes = out.shapes.iter().map(|s| format!("{:?}", s.shape)).collect();
    (shapes, out.viewport_output[&egui::ViewportId::ROOT].repaint_delay)
}

/// A pane with one working agent, settled (nothing gliding or fading in) by `time`.
fn breathing(ctx: &egui::Context, time: f64) -> (Agents, AgentsPane) {
    let agents = Agents::new(vec![with_status(agent(1, None), Status::Working)]);
    let mut pane = AgentsPane::new();
    for i in 0..40 {
        frame_at(ctx, &mut pane, &agents, time - 2.0 + i as f64 * 0.05, true);
    }
    (agents, pane)
}

#[test]
fn the_pulse_steps_twelve_times_a_second_and_holds_still_while_not_live() {
    assert_eq!(pulse::step(10.01), pulse::step(10.07), "one step");
    assert!(pulse::step(10.09) > pulse::step(10.07), "the next");
    assert!((pulse::until_next(10.0 + STEP * 0.25) - Duration::from_secs_f64(STEP * 0.75)).as_secs_f64().abs() < 1e-6);
    assert!(pulse::until_next(pulse::step(3.0)) > Duration::ZERO, "on a step's start, the next one");
    let mut p = Pulse::default();
    let live = p.tick(5.0, true);
    assert_eq!(p.tick(9.0, false), live, "still while the window isn't focused");
    assert_eq!(p.tick(9.0, true), pulse::step(9.0));
}

/// While a badge breathes, the pane asks for its next frame only when the next step of the
/// pulse starts (it asked every 33 ms before), and frames drawn between two steps draw the
/// same breath. (egui reports the delay less a frame's predicted time, which the pane adds.)
#[test]
fn a_breathing_badge_asks_for_a_frame_per_step_not_every_33_ms() {
    let ctx = context(true);
    let (agents, mut pane) = breathing(&ctx, 10.0);
    let at = pulse::step(10.0) + STEP * 0.1;
    let (a, delay) = frame_at(&ctx, &mut pane, &agents, at, true);
    assert!((delay.as_secs_f64() - STEP * 0.9).abs() < 2e-3, "the next step's start: {delay:?}");
    assert!(delay > Duration::from_millis(33), "slower than the old 30 fps: {delay:?}");
    let (b, _) = frame_at(&ctx, &mut pane, &agents, at + STEP * 0.5, true);
    assert_eq!(a, b, "the same step draws the same frame");
    let (c, _) = frame_at(&ctx, &mut pane, &agents, at + STEP, true);
    assert_ne!(a, c, "the next step breathes on");
}

/// With the window unfocused, a breathing badge stands still (a still frame, as last drawn)
/// and asks for no frames of its own: only the age's next change.
#[test]
fn an_unfocused_window_shows_a_still_frame_and_asks_for_no_breathing_frames() {
    let ctx = context(true);
    let (agents, mut pane) = breathing(&ctx, 10.0);
    let (a, _) = frame_at(&ctx, &mut pane, &agents, 10.0, false);
    let (b, delay) = frame_at(&ctx, &mut pane, &agents, 10.7, false);
    assert_eq!(a, b, "still");
    assert!(delay > Duration::from_secs(1), "no breathing frames: {delay:?}");
}

/// With nothing breathing, the pane asks for a frame only when an age label would read
/// differently (an agent just started says `now` until it's 5 seconds old), not every second.
#[test]
fn with_nothing_breathing_the_pane_asks_for_a_frame_when_an_age_would_change() {
    let ctx = context(true);
    let agents = Agents::new(vec![agent(1, None)]);
    let mut pane = AgentsPane::new();
    let mut delay = Duration::ZERO;
    for i in 0..40 {
        delay = frame_at(&ctx, &mut pane, &agents, 10.0 + i as f64 * 0.05, true).1;
    }
    assert!(delay > Duration::from_secs(3) && delay <= Duration::from_secs(5), "when `now` turns `5s`: {delay:?}");
}

#[test]
fn an_age_changes_at_the_next_unit_it_shows() {
    use crate::agents::model::elapsed_changes_in;
    let secs = Duration::from_secs;
    assert_eq!(elapsed_changes_in(secs(2)), secs(3), "`now` to `5s`");
    assert_eq!(elapsed_changes_in(Duration::from_millis(42_300)), Duration::from_millis(700), "`42s` to `43s`");
    assert_eq!(elapsed_changes_in(secs(600)), secs(60), "`10m` to `11m`");
    assert_eq!(elapsed_changes_in(secs(7300)), secs(3500), "`2h` to `3h`");
    assert_eq!(elapsed_changes_in(secs(200_000)), secs(59_200), "`2d` to `3d`");
}

/// Five agents, the first with a name too long for its line and no task.
fn with_a_long_name() -> Agents {
    let mut list: Vec<Agent> = (1..=5).map(|n| agent(n, None)).collect();
    list[0].name = "a very long name for an agent ".repeat(8);
    Agents::new(list)
}

/// Runs `f` with a painter in an 800×600 window.
fn with_painter<R>(f: impl FnOnce(&Painter) -> R) -> R {
    let ctx = context(true);
    let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), ..Default::default() };
    let mut f = Some(f);
    let mut out = None;
    let _ = ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| out = f.take().map(|f| f(ui.painter())));
    });
    out.expect("a frame ran")
}

#[test]
fn the_long_titles_are_worked_out_once_while_nothing_they_depend_on_changes() {
    let ctx = context(true);
    let agents = with_a_long_name();
    let mut pane = AgentsPane::new();
    frame_at(&ctx, &mut pane, &agents, 10.0, true);
    assert_eq!(pane.view.titles.made, 1, "worked out on the first frame");
    for i in 1..20 {
        frame_at(&ctx, &mut pane, &agents, 10.0 + i as f64 * 0.05, true);
        assert_eq!(pane.view.titles.made, 1, "frame {i} took the cache");
    }
}

#[test]
fn the_long_titles_are_worked_out_again_when_the_width_viewing_or_rows_change() {
    let agents = with_a_long_name();
    let rows = Arc::new(Rows::new(&agents, &Library::new()));
    let now = Instant::now();
    let mut titles = Titles::default();
    let viewing = Viewing::default();
    with_painter(|p| {
        let check = |titles: &mut Titles, rows: &Arc<Rows>, width: f32, viewing: &Viewing, made: u64| {
            let got = titles.long(p, rows, width, viewing, now);
            assert_eq!(titles.made, made);
            assert_eq!(got, paint::long_titles(p, rows, width, viewing, now), "the same answer as working it out");
            got
        };
        let long = check(&mut titles, &rows, 400.0, &viewing, 1);
        assert!(long.contains(&key(1)), "the long name runs on");
        check(&mut titles, &rows, 400.0, &viewing, 1);
        check(&mut titles, &rows, 300.0, &viewing, 2);
        let viewing = Viewing { primary: Some(2), panes: vec![2], ..Default::default() };
        check(&mut titles, &rows, 300.0, &viewing, 3);
        check(&mut titles, &rows, 300.0, &viewing, 3);
        let again = Arc::new(Rows::new(&Agents::new((1..=5).map(|n| agent(n, None)).collect()), &Library::new()));
        assert_ne!(again.generation, rows.generation);
        check(&mut titles, &again, 300.0, &viewing, 4);
    });
}

#[test]
fn the_long_titles_are_worked_out_again_when_an_age_label_changes() {
    let mut list: Vec<Agent> = (1..=3).map(|n| agent(n, None)).collect();
    list[0].name = "a very long name for an agent ".repeat(8);
    let now = Instant::now();
    for a in &mut list {
        a.since = now - Duration::from_secs(2);
    }
    let rows = Arc::new(Rows::new(&Agents::new(list), &Library::new()));
    let viewing = Viewing::default();
    let mut titles = Titles::default();
    with_painter(|p| {
        titles.long(p, &rows, 400.0, &viewing, now);
        assert_eq!(titles.made, 1);
        titles.long(p, &rows, 400.0, &viewing, now + Duration::from_millis(2900));
        assert_eq!(titles.made, 1, "`now` until 5 s: cached");
        titles.long(p, &rows, 400.0, &viewing, now + Duration::from_millis(3001));
        assert_eq!(titles.made, 2, "the label reads `5s`: worked out again");
        titles.long(p, &rows, 400.0, &viewing, now + Duration::from_millis(3100));
        assert_eq!(titles.made, 2, "and cached for the next change");
    });
}

/// How long 1000 calls of `paint::long_titles` take against 1000 of `Titles::long`, with 200
/// agents: run with `cargo test --lib time_long_titles -- --ignored --nocapture`.
#[test]
#[ignore]
fn time_long_titles_cached_vs_not() {
    let list: Vec<Agent> = (1..=200)
        .map(|n| {
            let mut a = agent(n, None);
            a.name = format!("agent number {n} with a name {}", "long ".repeat(n as usize % 20));
            a
        })
        .collect();
    let rows = Arc::new(Rows::new(&Agents::new(list), &Library::new()));
    let viewing = Viewing::default();
    let now = Instant::now();
    with_painter(|p| {
        let start = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(paint::long_titles(p, &rows, 400.0, &viewing, now));
        }
        let plain = start.elapsed();
        let mut titles = Titles::default();
        let start = Instant::now();
        for _ in 0..1000 {
            std::hint::black_box(titles.long(p, &rows, 400.0, &viewing, now));
        }
        println!("1000 x long_titles: {plain:?}; 1000 x Titles::long: {:?} (made {})", start.elapsed(), titles.made);
    });
}

/// Over a second of a working agent's badge breathing, following each frame's own request for
/// the next (as the window's event loop does, egui having taken a frame's predicted time off
/// it), the pane draws 12 frames, a phase each: it drew 30 before. Unfocused, it asks for none.
#[test]
fn a_second_of_breathing_is_twelve_frames_and_none_while_unfocused() {
    let ctx = context(true);
    let (agents, mut pane) = breathing(&ctx, 10.0);
    let frames = |pane: &mut AgentsPane, focused: bool| {
        let (mut t, mut n, mut phases) = (10.0, 0, std::collections::HashSet::new());
        while t < 11.0 {
            let (shapes, delay) = frame_at(&ctx, pane, &agents, t, focused);
            phases.insert(shapes);
            n += 1;
            t += delay.as_secs_f64() + 1.0 / 60.0;
        }
        (n, phases.len())
    };
    let (n, phases) = frames(&mut pane, true);
    assert!((12..=13).contains(&n), "{n} frames in a second");
    assert_eq!(phases, n, "each one a new phase");
    assert_eq!(frames(&mut pane, false), (1, 1), "unfocused: one still frame, then only the age's next change");
}
