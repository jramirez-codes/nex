//! The frame loop at rest: no polling, repainting or session snapshots while nothing
//! changes (see `App::poll_background`).

use std::time::{Duration, Instant};

use egui::{Event, Pos2};

use crate::app::actions::Action;
use crate::app::tests::{DESKTOP, TestApp};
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

/// A frame as the next process poll comes due.
fn poll(win: &mut TestApp) -> egui::FullOutput {
    win.app.timers.last_proc_poll = Instant::now() - PROCESS_POLL_INTERVAL * 2;
    let out = win.frame(Vec::new());
    win.finish_proc_poll();
    out
}

/// Due polls until one finds nothing to follow, then lets what the others started (a title
/// rolling in) finish on egui's clock. The first poll may still be the one that learns the
/// shells' names (where they print their prompt before any poll ran, as on macOS): forget
/// them, so every OS goes through that.
fn poll_until_quiet(win: &mut TestApp) {
    for (_, t) in win.app.panes.terminals_mut() {
        t.process.clear();
    }
    poll(win);
    assert!(win.app.timers.poll_armed, "a poll that learned something stays armed");
    for _ in 0..10 {
        if !win.app.timers.poll_armed {
            break;
        }
        poll(win);
    }
    win.t += 60.0;
    win.frames(2);
}

fn quiet_config() -> Config {
    Config { cursor_blink: false, ..Default::default() }
}

#[test]
fn an_idle_window_asks_for_no_repaint() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    poll_until_quiet(&mut win);
    assert!(!win.app.timers.poll_armed, "the poll found nothing to follow");
    for _ in 0..5 {
        let out = win.frame(Vec::new());
        assert_eq!(repaint_delay(&out), Duration::MAX, "asked to repaint by {:?}", win.ctx.repaint_causes());
    }
}

#[test]
fn activity_arms_the_poll() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    poll_until_quiet(&mut win);
    assert_eq!(repaint_delay(&win.frame(Vec::new())), Duration::MAX);
    let out = win.frame(vec![Event::PointerMoved(Pos2::new(300.0, 300.0))]);
    assert!(win.app.timers.poll_armed);
    assert!(repaint_delay(&out) <= PROCESS_POLL_INTERVAL, "asked to wait {:?}", repaint_delay(&out));
}

#[test]
fn hidden_tabs_are_polled_less_often() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 2);
    settle_shells(&mut win);
    let shown: Vec<_> = win.app.cur_tab().unwrap().root.panes();
    let hidden = win.terminals().into_iter().find(|id| !shown.contains(id)).expect("a hidden terminal");
    let shown = shown[0];
    let polls = |win: &TestApp, id| win.app.panes.terminal(id).unwrap().proc_polls;
    win.app.timers.hidden_polled = Instant::now();
    let (s0, h0) = (polls(&win, shown), polls(&win, hidden));
    for n in 1..=3 {
        poll(&mut win);
        assert_eq!(polls(&win, shown), s0 + n, "the shown terminal is polled every time");
    }
    assert_eq!(polls(&win, hidden), h0, "the hidden one waits for HIDDEN_POLL_INTERVAL");
    win.app.timers.hidden_polled = Instant::now() - HIDDEN_POLL_INTERVAL;
    poll(&mut win);
    assert_eq!(polls(&win, hidden), h0 + 1);
    poll(&mut win);
    assert_eq!(polls(&win, hidden), h0 + 1);
}

#[test]
fn no_snapshot_while_nothing_changes() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    // A baseline, so that an unchanged window never writes; the real session file is never
    // touched while `save_session` is off.
    poll(&mut win);
    win.app.session.saved_session = Some(win.app.snapshot_session().unwrap().to_json());
    win.app.session.dirty = false;
    win.app.session.save_session = true;
    let before = win.app.session.snapshots.get();
    for _ in 0..4 {
        poll(&mut win);
    }
    assert_eq!(win.app.session.snapshots.get(), before, "nothing changed, nothing snapshotted");
    win.app.session.save_session = false;
    win.act(Action::Split(Axis::Horizontal));
    assert!(win.app.session.dirty, "a split marks the session dirty");
}

#[test]
fn the_process_poll_reads_off_the_ui_thread() {
    use crate::app::PROC_READS_HERE;
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    let shown = win.app.cur_tab().unwrap().root.panes()[0];
    let polls = |win: &TestApp| win.app.panes.terminal(shown).unwrap().proc_polls;
    let before = polls(&win);
    win.app.timers.last_proc_poll = Instant::now() - PROCESS_POLL_INTERVAL * 2;
    win.frame(Vec::new());
    assert!(win.app.timers.proc_reads.running(), "a due poll starts the read");
    assert_eq!(PROC_READS_HERE.with(|n| n.get()), 0, "the UI thread read process info");
    win.finish_proc_poll();
    assert_eq!(polls(&win), before + 1, "the read's result was applied once");
    assert_eq!(PROC_READS_HERE.with(|n| n.get()), 0, "the UI thread read process info");
}

#[test]
fn a_process_change_arms_the_poll_and_marks_the_session() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    poll_until_quiet(&mut win);
    assert!(!win.app.timers.poll_armed);
    let id = win.app.cur_tab().unwrap().root.panes()[0];
    let real = win.app.panes.terminal(id).unwrap().process.clone();
    win.app.panes.terminal_mut(id).unwrap().process = "wrong".into();
    win.app.session.dirty = false;
    poll(&mut win);
    assert!(win.app.timers.poll_armed, "a change found by the read arms the poll");
    assert!(win.app.session.dirty, "a change found by the read marks the session");
    assert_eq!(win.app.panes.terminal(id).unwrap().process, real);
}

#[test]
fn a_read_for_a_replaced_pane_is_dropped() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    let id = win.app.cur_tab().unwrap().root.panes()[0];
    let t = win.app.panes.terminal_mut(id).unwrap();
    t.process = "mine".into();
    let (pid, polls, stamp) = (t.pid().expect("a local shell"), t.proc_polls, t.process_stamp());
    let stale = crate::platform::ProcInfo { name: Some("stale".into()), ..Default::default() };
    // No real poll comes due while the test's read is out (it would read the shell for real).
    win.app.timers.last_proc_poll = Instant::now();
    let wake = win.ctx.clone();
    win.app.timers.proc_reads.start("test-proc-read", wake, move || vec![(id, pid + 1, stamp, stale)]);
    win.finish_proc_poll();
    let t = win.app.panes.terminal(id).unwrap();
    assert_eq!((t.process.as_str(), t.proc_polls), ("mine", polls), "a read for another pid was applied");
}

#[test]
fn a_read_older_than_a_ui_refresh_is_dropped() {
    use crate::platform::ProcInfo;
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    let id = win.app.cur_tab().unwrap().root.panes()[0];
    let t = win.app.panes.terminal_mut(id).unwrap();
    let (pid, old) = (t.pid().expect("a local shell"), t.process_stamp());
    // A refresh on the UI thread (a title arriving) lands while a read is out.
    t.apply_process_info(ProcInfo { name: Some("claude".into()), ..Default::default() });
    let read = |name: &str, stamp| {
        let info = ProcInfo { name: Some(name.into()), ..Default::default() };
        vec![(id, pid, stamp, info)]
    };
    // No real poll comes due while the test's reads are out: its read of the shell would
    // (rightly) overwrite what these say.
    win.app.timers.last_proc_poll = Instant::now();
    let (wake, stale) = (win.ctx.clone(), read("zsh", old));
    win.app.timers.proc_reads.start("test-proc-read", wake, move || stale);
    win.finish_proc_poll();
    assert_eq!(win.app.panes.terminal(id).unwrap().process, "claude", "a read from before the refresh won");
    let current = win.app.panes.terminal(id).unwrap().process_stamp();
    win.app.timers.last_proc_poll = Instant::now();
    let (wake, fresh) = (win.ctx.clone(), read("zsh", current));
    win.app.timers.proc_reads.start("test-proc-read", wake, move || fresh);
    win.finish_proc_poll();
    assert_eq!(win.app.panes.terminal(id).unwrap().process, "zsh", "a current read was dropped");
}

/// A poll that comes due while the last read is still out starts none: the poll stays armed,
/// and hidden tabs stay due, so the next poll reads them.
#[test]
fn a_poll_while_a_read_is_out_stays_armed_and_keeps_hidden_tabs_due() {
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 2);
    settle_shells(&mut win);
    poll_until_quiet(&mut win);
    // A read that doesn't come in until the test lets it.
    let (release, held) = std::sync::mpsc::channel::<()>();
    win.app.timers.proc_reads.start("test-proc-read", win.ctx.clone(), move || {
        let _ = held.recv();
        Vec::new()
    });
    let hidden_since = Instant::now() - HIDDEN_POLL_INTERVAL * 2;
    win.app.timers.hidden_polled = hidden_since;
    win.app.timers.last_proc_poll = Instant::now() - PROCESS_POLL_INTERVAL * 2;
    win.frame(Vec::new());
    assert!(win.app.timers.proc_reads.running(), "the read still out was replaced");
    assert!(win.app.timers.poll_armed, "the poll disarmed with nothing read");
    assert_eq!(win.app.timers.hidden_polled, hidden_since, "hidden tabs counted as read");
    release.send(()).unwrap();
    win.finish_proc_poll();
    // The next due poll reads them, hidden ones included.
    let hidden = win.terminals().into_iter().find(|id| !win.app.cur_tab().unwrap().root.panes().contains(id)).expect("a hidden terminal");
    let before = win.app.panes.terminal(hidden).unwrap().proc_polls;
    poll(&mut win);
    assert_eq!(win.app.panes.terminal(hidden).unwrap().proc_polls, before + 1, "the hidden tab missed its read");
    assert!(win.app.timers.hidden_polled > hidden_since);
}

/// A read that changed something, taken in the frame a poll comes due, keeps the poll armed
/// (the due poll doesn't disarm it for finding nothing else).
#[test]
fn a_change_read_in_the_frame_a_poll_is_due_keeps_it_armed() {
    use crate::platform::ProcInfo;
    let mut win = TestApp::with_tabs(quiet_config(), DESKTOP, 1);
    settle_shells(&mut win);
    poll_until_quiet(&mut win);
    assert!(!win.app.timers.poll_armed);
    let id = win.app.cur_tab().unwrap().root.panes()[0];
    let t = win.app.panes.terminal(id).unwrap();
    let (pid, stamp) = (t.pid().expect("a local shell"), t.process_stamp());
    let read = vec![(id, pid, stamp, ProcInfo { name: Some("something-else".into()), ..t.process_info() })];
    win.app.timers.proc_reads.start("test-proc-read", win.ctx.clone(), move || read);
    while !win.app.timers.proc_reads.thread_ended() {
        std::thread::sleep(Duration::from_millis(1));
    }
    win.app.timers.last_proc_poll = Instant::now() - PROCESS_POLL_INTERVAL * 2;
    win.app.timers.hidden_polled = Instant::now();
    win.frame(Vec::new());
    assert_eq!(win.app.panes.terminal(id).unwrap().process, "something-else", "the read wasn't applied");
    assert!(win.app.timers.poll_armed, "the due poll disarmed after a change");
}

#[test]
fn the_clear_color_changes_with_translucency_only() {
    use crate::app::clear_color_changed;
    use crate::ui::backdrop::Backdrop;
    let solid = Backdrop::default();
    let clear = Backdrop { translucent: true, ..solid };
    assert!(clear_color_changed(solid, clear));
    assert!(clear_color_changed(clear, solid));
    let wallpaper = Backdrop { wallpaper: true, blurred: true, translucent: true };
    assert!(!clear_color_changed(clear, wallpaper));
    assert!(!clear_color_changed(solid, Backdrop { blurred: true, ..solid }));
}
