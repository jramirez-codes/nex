//! Attention dots at rest: an unfocused window asks for no repaint for them, and a focused one
//! pulses a few times and then settles (see `tabs::attention_phase`), and again when more
//! attention comes.

use std::time::{Duration, Instant};

use crate::app::actions::Action;
use crate::app::chrome::tabs::{ATTENTION_CYCLES, ATTENTION_PULSE};
use crate::app::tests::{DESKTOP, STEP, TestApp};
use crate::app::{HIDDEN_POLL_INTERVAL, PROCESS_POLL_INTERVAL};
use crate::config::Config;
use crate::pane::Axis;

/// How long the frame asked to wait before the next one (`Duration::MAX`: for ever).
fn repaint_delay(out: &egui::FullOutput) -> Duration {
    out.viewport_output[&egui::ViewportId::ROOT].repaint_delay
}

/// Frames, with a pause between them, until every shell has printed its prompt and nothing
/// more arrives.
fn settle_shells(win: &mut TestApp) {
    let output = |win: &TestApp| win.app.panes.terminals().map(|(_, t)| t.generation).sum::<u64>();
    let (mut last, mut quiet) = (u64::MAX, 0);
    for _ in 0..200 {
        std::thread::sleep(Duration::from_millis(25));
        win.frame(Vec::new());
        let now = output(win);
        quiet = if now == last && now > 0 { quiet + 1 } else { 0 };
        last = now;
        if quiet >= 8 {
            break;
        }
    }
    win.app.timers.trim_heap_at = None;
    // The start-up animations (the dog's intro) run on egui's clock: let it finish.
    win.t += 60.0;
    win.frames(2);
}

/// A frame in a window that is `focused`.
fn frame(win: &mut TestApp, focused: bool) -> egui::FullOutput {
    let mut input = win.input(Vec::new());
    input.focused = focused;
    win.frame_with(input)
}

/// A frame, in a window that is `focused`, as the next process poll comes due.
fn poll(win: &mut TestApp, focused: bool) -> egui::FullOutput {
    win.app.timers.last_proc_poll = Instant::now() - PROCESS_POLL_INTERVAL * 2;
    // The hidden tab's terminal is due too: skipping it would keep the poll armed.
    win.app.timers.hidden_polled = Instant::now() - HIDDEN_POLL_INTERVAL;
    frame(win, focused)
}

/// Due polls until one finds nothing to follow, then lets what the others started finish on
/// egui's clock; all in a window that is `focused` or not.
fn poll_until_quiet(win: &mut TestApp, focused: bool) {
    for (_, t) in win.app.panes.terminals_mut() {
        t.process.clear();
    }
    poll(win, focused);
    assert!(win.app.timers.poll_armed, "a poll that learned something stays armed");
    for _ in 0..10 {
        if !win.app.timers.poll_armed {
            break;
        }
        poll(win, focused);
    }
    win.t += 60.0;
    for _ in 0..2 {
        frame(win, focused);
    }
}

fn quiet_config() -> Config {
    Config { cursor_blink: false, ..Default::default() }
}

/// Two tabs at rest in a window that is `focused` or not, the first (hidden, split in two) with
/// an attention dot on its first pane.
fn with_a_dot(focused: bool) -> TestApp {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 2);
    win.app.show_tab(0);
    win.act(Action::Split(Axis::Horizontal));
    win.app.show_tab(1);
    win.frames(2);
    assert_eq!(win.app.tabs[0].root.panes().len(), 2, "the hidden tab is split");
    settle_shells(&mut win);
    poll_until_quiet(&mut win, focused);
    let id = win.app.tabs[0].root.panes()[0];
    win.app.panes.terminal_mut(id).unwrap().attention = true;
    win
}

fn dot_is_set(win: &TestApp) -> bool {
    let id = win.app.tabs[0].root.panes()[0];
    win.app.panes.terminal(id).is_some_and(|t| t.attention)
}

#[test]
fn an_unfocused_window_with_an_attention_dot_asks_for_no_repaint() {
    let mut win = with_a_dot(false);
    for _ in 0..5 {
        let out = frame(&mut win, false);
        assert_eq!(repaint_delay(&out), Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
    }
    assert!(dot_is_set(&win), "the dot stays until the tab is looked at");
}

#[test]
fn a_focused_window_pulses_then_settles() {
    let mut win = with_a_dot(true);
    let first = frame(&mut win, true);
    assert!(repaint_delay(&first) <= Duration::from_millis(33), "asked to wait {:?}", repaint_delay(&first));
    let frames = ((ATTENTION_CYCLES * ATTENTION_PULSE + 0.5) / STEP) as usize;
    for _ in 0..frames {
        frame(&mut win, true);
    }
    // A poll that came due meanwhile (on the real clock) is let to finish.
    poll_until_quiet(&mut win, true);
    for _ in 0..3 {
        let out = frame(&mut win, true);
        assert_eq!(repaint_delay(&out), Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
    }
    assert!(dot_is_set(&win), "the dot stays until the tab is looked at");
}

/// Lets a focused window's dot pulse out and settle.
fn settle_the_pulse(win: &mut TestApp) {
    let frames = ((ATTENTION_CYCLES * ATTENTION_PULSE + 0.5) / STEP) as usize;
    for _ in 0..frames {
        frame(win, true);
    }
    poll_until_quiet(win, true);
    let out = frame(win, true);
    assert_eq!(repaint_delay(&out), Duration::MAX, "settled; asked to repaint by {:?}", win.ctx.repaint_causes());
}

/// More attention on the tab with the settled dot: its second pane rings too.
fn ring_second_pane(win: &mut TestApp) {
    let id = win.app.tabs[0].root.panes()[1];
    win.app.panes.terminal_mut(id).unwrap().attention = true;
}

#[test]
fn more_attention_pulses_the_settled_dot_again() {
    let mut win = with_a_dot(true);
    settle_the_pulse(&mut win);
    ring_second_pane(&mut win);
    let out = frame(&mut win, true);
    assert!(repaint_delay(&out) <= Duration::from_millis(33), "pulses again; asked to wait {:?}", repaint_delay(&out));
    settle_the_pulse(&mut win);
}

#[test]
fn more_attention_in_an_unfocused_window_stays_quiet() {
    let mut win = with_a_dot(true);
    settle_the_pulse(&mut win);
    ring_second_pane(&mut win);
    for _ in 0..5 {
        let out = frame(&mut win, false);
        assert_eq!(repaint_delay(&out), Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
    }
    // Back in focus, the new attention gets its pulse.
    let out = frame(&mut win, true);
    assert!(repaint_delay(&out) <= Duration::from_millis(33), "asked to wait {:?}", repaint_delay(&out));
}
