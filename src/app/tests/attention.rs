//! Attention dots at rest: an unfocused window asks for no repaint for them, and a focused one
//! pulses a few times and then settles (see `tabs::attention_phase`), and again when something
//! new asks for the user (not when a tab is merely reordered).

use std::time::{Duration, Instant};

use crate::agents::model::{AgentKey, AgentKind, Probe, Source};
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

/// All the shells' output so far.
fn output(win: &TestApp) -> u64 {
    win.app.panes.terminals().map(|(_, t)| t.generation).sum()
}

/// Frames, with a pause between them, until every shell has printed (its prompt) and nothing
/// more has arrived for half a second: on a loaded machine a shell's late title would ask for
/// a repaint of its own (`HIDDEN_TITLE_REPAINT`) in the middle of a test.
fn settle_shells(win: &mut TestApp) {
    let (mut last, mut quiet) = (u64::MAX, 0);
    for _ in 0..400 {
        std::thread::sleep(Duration::from_millis(25));
        win.frame(Vec::new());
        let now = output(win);
        let all_printed = win.app.panes.terminals().all(|(_, t)| t.generation > 0);
        quiet = if now == last && all_printed { quiet + 1 } else { 0 };
        last = now;
        if quiet >= 20 {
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
    let out = frame(win, focused);
    win.finish_proc_poll_with(|win| {
        frame(win, focused);
    });
    out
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

/// A frame, in a window that is `focused`, that no shell had a part in: on a loaded machine a
/// shell can print late, which asks for its own repaint and arms the process poll. Such frames
/// are let run until the poll has nothing more to follow. Returns how long the quiet frame
/// asked to wait.
fn quiet_frame(win: &mut TestApp, focused: bool) -> Duration {
    for _ in 0..50 {
        let before = output(win);
        let out = frame(win, focused);
        if !win.app.timers.poll_armed && output(win) == before {
            return repaint_delay(&out);
        }
        std::thread::sleep(Duration::from_millis(25));
        poll(win, focused);
    }
    panic!("the shells never went quiet");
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
        let delay = quiet_frame(&mut win, false);
        assert_eq!(delay, Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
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
        let delay = quiet_frame(&mut win, true);
        assert_eq!(delay, Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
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
    let delay = quiet_frame(win, true);
    assert_eq!(delay, Duration::MAX, "settled; asked to repaint by {:?}", win.ctx.repaint_causes());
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
        let delay = quiet_frame(&mut win, false);
        assert_eq!(delay, Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
    }
    // Back in focus, the new attention gets its pulse.
    let out = frame(&mut win, true);
    assert!(repaint_delay(&out) <= Duration::from_millis(33), "asked to wait {:?}", repaint_delay(&out));
}

#[test]
fn reordering_tabs_does_not_pulse_a_settled_dot_again() {
    // Three tabs, the last showing, a settled dot on the middle one.
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 3);
    settle_shells(&mut win);
    poll_until_quiet(&mut win, true);
    let id = win.app.tabs[1].root.panes()[0];
    win.app.panes.terminal_mut(id).unwrap().attention = true;
    settle_the_pulse(&mut win);
    // Drag the first tab onto the second: the strip stops drawing the pass it reorders in, so
    // the dot misses that pass.
    let (first, second) = (win.app.tabs[0].uid, win.app.tabs[1].uid);
    let from = win.app.chrome.strip.tab_rects[&first].rect.center();
    let to = win.app.chrome.strip.tab_rects[&second].rect.center();
    win.drag(from, to, 6, 0);
    assert_eq!(win.app.tabs[1].uid, first, "the tabs were reordered");
    // The strip's own motion is done well within a second; a pulse would run for 4.8 s. The
    // tab shown by the drag arms the process poll: let it run out, on the same clock.
    for _ in 0..(1.0 / STEP) as usize {
        frame(&mut win, true);
    }
    for _ in 0..10 {
        if !win.app.timers.poll_armed {
            break;
        }
        poll(&mut win, true);
    }
    let delay = quiet_frame(&mut win, true);
    assert_eq!(delay, Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
    assert!(win.app.panes.terminal(id).is_some_and(|t| t.attention), "the dot is still there");
}

#[test]
fn one_attention_taking_anothers_place_pulses_again() {
    // The count stays at one: the first pane is looked at as the second rings.
    let mut win = with_a_dot(true);
    settle_the_pulse(&mut win);
    let [a, b] = [0, 1].map(|k| win.app.tabs[0].root.panes()[k]);
    win.app.panes.terminal_mut(a).unwrap().attention = false;
    win.app.panes.terminal_mut(b).unwrap().attention = true;
    let out = frame(&mut win, true);
    assert!(repaint_delay(&out) <= Duration::from_millis(33), "pulses again; asked to wait {:?}", repaint_delay(&out));
    settle_the_pulse(&mut win);
}

/// Claude Code in pane `pane` (tab `tab`), reporting `status` (its own word for it).
fn agent(pane: u64, tab: usize, status: &str) -> Probe {
    let now = Instant::now();
    Probe {
        pane: AgentKey::Pane(pane),
        tab: Some(tab),
        kind: AgentKind::CLAUDE,
        title: "Refactor the session reader".into(),
        mark: Some("✳".into()),
        cwd: None,
        session_name: None,
        session_status: Some(status.into()),
        attention: false,
        last_output: now - Duration::from_secs(30),
        last_input: now - Duration::from_secs(30),
        source: Source::Local,
        reported: None,
        team: Default::default(),
    }
}

/// Tab `uid`'s attention generation (see `tabs::AttentionSources`): a new one pulses its dot.
fn generation(win: &TestApp, uid: u64) -> u64 {
    win.app.chrome.strip.tab_attention.get(&uid).map_or(0, |a| a.generation())
}

#[test]
fn the_same_agent_needing_you_again_pulses_the_dot_again() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 2);
    settle_shells(&mut win);
    poll_until_quiet(&mut win, true);
    // Hold off the process poll, which would find no agents in these shells.
    win.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let (uid, pane) = (win.app.tabs[0].uid, win.app.tabs[0].root.panes()[0]);
    // An agent at work in the hidden tab's pane, then needing you: something new asks.
    win.app.agents.tracker.update(vec![agent(pane, 0, "busy")], Instant::now());
    frame(&mut win, true);
    assert!(!win.app.agents.tracker.wants_you(pane));
    let before = generation(&win, uid);
    win.app.agents.tracker.update(vec![agent(pane, 0, "waiting")], Instant::now());
    frame(&mut win, true);
    let asked = generation(&win, uid);
    assert!(asked > before, "the dot comes, pulsing");
    // Back to work, not looked at: the dot stays, and nothing new asks.
    win.app.agents.tracker.update(vec![agent(pane, 0, "busy")], Instant::now());
    frame(&mut win, true);
    assert!(win.app.agents.tracker.wants_you(pane), "the dot stays until the tab is looked at");
    assert_eq!(generation(&win, uid), asked, "working again doesn't pulse it");
    // Needing you again, in the same pane (still one pane asking): it pulses again.
    win.app.agents.tracker.update(vec![agent(pane, 0, "waiting")], Instant::now());
    frame(&mut win, true);
    assert!(generation(&win, uid) > asked, "needing you again pulses the dot");
}
