//! An agent takes the mouse, yet a mouse selects in its pane: a drag or a double click selects
//! and shows the edit menu (as does a right click on the selection), and only a plain click
//! reaches the program. A program that isn't an agent gets the mouse as before.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};

use crate::app::ssh::hosts::direct_target;
use crate::app::tests::{DESKTOP, SETTLE, TestApp, btn};
use crate::config::Config;
use crate::pane::PaneId;
use crate::platform::ProcInfo;
use crate::remote::host::{Snapshot, State};
use crate::remote::ssh::Server;
use crate::remote::ssh::host::RemoteHost;
use crate::terminal::RemotePane;
use crate::ui::edit_menu::MenuItem;

/// Frames for the menu to fade in (its fade is 0.2s; a frame is 16ms).
const FADE_IN: usize = 20;

/// Terminals run a program that prints nothing, so no output clears a selection.
fn quiet() -> Config {
    Config { command: Some("sleep 3600".into()), ..Config::default() }
}

/// A window whose terminal is full of words, with mouse tracking on (as Claude Code turns it
/// on) and `argv` in its foreground; the terminal, its rect, and a point on its first word.
fn window(cfg: Config, argv: &[&str]) -> (TestApp, PaneId, Rect, Pos2) {
    let mut s = TestApp::with_tabs(cfg, DESKTOP, 1);
    // No process poll overwrites what is set up here.
    s.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    s.finish_proc_poll();
    let (id, r) = s.terminal();
    let rows: String = (0..60).map(|_| "hello world from a terminal\r\n").collect();
    let t = s.app.panes.terminal_mut(id).unwrap();
    t.apply_process_info(ProcInfo { name: Some(argv[0].into()), cwd: None, argv: argv.iter().map(ToString::to_string).collect(), job: Some(4242) });
    let modes = "\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1006h";
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    parser.advance(&mut *t.term.lock(), format!("\x1b[2J\x1b[H{rows}{modes}").as_bytes());
    (s, id, r, Pos2::new(r.left() + 20.0, r.center().y))
}

fn ssh_agent(cfg: Config) -> (TestApp, PaneId, Rect, Pos2) {
    window(cfg, &["ssh", "nex-test.invalid", "nex-host attach 3fa91c0e"])
}

/// What was sent to the program since the last call.
fn sent(s: &TestApp, id: PaneId) -> String {
    let bytes = std::mem::take(&mut *s.app.panes.terminal(id).unwrap().written.lock().unwrap());
    String::from_utf8(bytes).unwrap()
}

/// Move the pointer to `p` and drop the motion report that makes.
fn hover(s: &mut TestApp, id: PaneId, p: Pos2) -> String {
    s.frame(vec![Event::PointerMoved(p)]);
    sent(s, id)
}

fn selection(s: &TestApp, id: PaneId) -> Option<String> {
    s.app.panes.terminal(id).unwrap().selection_text()
}

fn first_item(s: &TestApp) -> Option<MenuItem> {
    s.app.edit_menu_items().and_then(|m| m.first().copied())
}

fn drag(s: &mut TestApp, id: PaneId, p: Pos2) {
    hover(s, id, p);
    s.drag(p, p + Vec2::new(120.0, 0.0), 6, 2);
    s.frames(FADE_IN);
}

fn right_click(s: &mut TestApp, pos: Pos2) {
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    s.frame(vec![Event::PointerMoved(pos), button(true)]);
    s.frame(vec![button(false)]);
    s.frames(FADE_IN);
}

#[test]
fn a_drag_over_an_agent_selects_and_shows_the_menu() {
    let (mut s, id, _, p) = ssh_agent(quiet());
    drag(&mut s, id, p);
    assert!(selection(&s, id).is_some_and(|t| !t.is_empty()), "the drag didn't select");
    assert_eq!(first_item(&s), Some(MenuItem::Copy), "no menu after the drag");
    assert_eq!(sent(&s, id), "", "the program was told of the drag");
}

#[test]
fn a_plain_click_reaches_the_agent() {
    let (mut s, id, _, p) = ssh_agent(quiet());
    // The motion report names the cell the click should be at.
    let motion = hover(&mut s, id, p);
    let cell = motion.strip_prefix("\x1b[<35;").and_then(|m| m.strip_suffix('M')).expect("no motion report");
    s.click(p);
    s.frames(FADE_IN);
    assert_eq!(sent(&s, id), format!("\x1b[<0;{cell}M\x1b[<0;{cell}m"));
    assert_eq!(selection(&s, id), None);
    assert_eq!(first_item(&s), None);
}

#[test]
fn a_double_click_over_an_agent_selects_the_word() {
    let (mut s, id, _, p) = ssh_agent(quiet());
    s.click(p);
    s.click(p);
    s.frames(FADE_IN);
    assert_eq!(selection(&s, id).as_deref(), Some("hello"));
    assert_eq!(first_item(&s), Some(MenuItem::Copy), "no menu after a double click");
}

#[test]
fn a_right_click_on_nexs_selection_opens_the_menu_and_off_it_reaches_the_agent() {
    let (mut s, id, r, p) = ssh_agent(quiet());
    drag(&mut s, id, p);
    s.app.close_edit_menu(false);
    s.frames(FADE_IN);
    assert_eq!(first_item(&s), None);

    let on = p + Vec2::new(40.0, 0.0);
    hover(&mut s, id, on);
    right_click(&mut s, on);
    assert_eq!(first_item(&s), Some(MenuItem::Copy), "no menu on a right click on the selection");
    assert_eq!(sent(&s, id), "", "the program was told of it");

    s.app.close_edit_menu(false);
    s.frames(FADE_IN);
    let off = Pos2::new(r.right() - 40.0, r.bottom() - 40.0);
    hover(&mut s, id, off);
    right_click(&mut s, off);
    assert!(sent(&s, id).starts_with("\x1b[<2;"), "a right click off the selection wasn't reported");
    assert_eq!(first_item(&s), None);
}

/// Hover reports would let an agent redraw over the selection: none while there is one,
/// whether the menu is open, closed or turned off.
#[test]
fn hovering_over_a_selection_reports_no_motion() {
    for selection_menu in [true, false] {
        let (mut s, id, r, p) = ssh_agent(Config { selection_menu, ..quiet() });
        drag(&mut s, id, p);
        assert_eq!(first_item(&s).is_some(), selection_menu);
        let away = Pos2::new(r.right() - 40.0, r.bottom() - 40.0);
        assert_eq!(hover(&mut s, id, away), "", "menu {selection_menu}");

        s.app.close_edit_menu(false);
        s.frames(FADE_IN);
        assert!(selection(&s, id).is_some());
        assert_eq!(hover(&mut s, id, p), "", "menu {selection_menu}, closed");

        s.app.panes.terminal(id).unwrap().term.lock().selection = None;
        assert!(hover(&mut s, id, away).starts_with("\x1b[<35;"), "motion isn't reported with nothing selected");
    }
}

/// A click whose pointer slips over a cell's edge, or drags out and back, is still a click.
#[test]
fn a_press_that_selects_nothing_reaches_the_agent() {
    for out in [0.5, 60.0] {
        let (mut s, id, r, p) = ssh_agent(quiet());
        // Just inside the right edge of the third cell.
        let edge = Pos2::new(r.left() + 3.0 * s.app.pane_metrics(id).width - 0.25, p.y);
        let motion = hover(&mut s, id, edge);
        let cell = motion.strip_prefix("\x1b[<35;").and_then(|m| m.strip_suffix('M')).expect("no motion report");
        let slipped = edge + Vec2::new(0.5, 0.0);
        s.frame(vec![btn(edge, true)]);
        s.frame(vec![Event::PointerMoved(edge + Vec2::new(out, 0.0))]);
        let end = if out > 1.0 { edge } else { slipped };
        s.frame(vec![Event::PointerMoved(end)]);
        s.frame(vec![btn(end, false)]);
        s.frames(FADE_IN);
        assert_eq!(sent(&s, id), format!("\x1b[<0;{cell}M\x1b[<0;{cell}m"), "out {out}");
        assert_eq!(selection(&s, id), None, "out {out}");
        assert_eq!(first_item(&s), None, "out {out}");
    }
}

/// `bytes` printed by the program in terminal `id`.
fn print(s: &TestApp, id: PaneId, bytes: &str) {
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    parser.advance(&mut *s.app.panes.terminal(id).unwrap().term.lock(), bytes.as_bytes());
}

/// A long drag is never a click, though it selects nothing: over blank cells, or over text
/// the agent erases on the way.
#[test]
fn a_long_drag_that_selects_nothing_sends_nothing() {
    for erased in [false, true] {
        let (mut s, id, _, p) = ssh_agent(quiet());
        // The words end well before the blank cells.
        let from = if erased { p } else { p + Vec2::new(400.0, 0.0) };
        let to = from + Vec2::new(120.0, 0.0);
        hover(&mut s, id, from);
        s.frame(vec![btn(from, true)]);
        s.frame(vec![Event::PointerMoved(to)]);
        if erased {
            print(&s, id, "\x1b[2J");
        }
        s.frame(vec![btn(to, false)]);
        s.frames(FADE_IN);
        assert_eq!(sent(&s, id), "", "erased {erased}");
        assert!(s.app.panes.terminal(id).unwrap().term.lock().selection.is_none(), "erased {erased}");
        assert_eq!(first_item(&s), None, "erased {erased}");
    }
}

/// A working agent erases and redraws its status line all the time, which drops a selection
/// over it: a drag across it still selects, whether it redraws between moves or at the end.
#[test]
fn a_drag_across_a_line_the_agent_redraws_selects() {
    let (mut s, id, r, p) = ssh_agent(quiet());
    let height = s.app.pane_metrics(id).height;
    // The row under the pressed one, counted from 1.
    let status = ((p.y - r.top()) / height) as usize + 2;
    let redraw = format!("\x1b[{status};1H\x1b[2Kworking");
    hover(&mut s, id, p);
    s.frame(vec![btn(p, true)]);
    for rows in [1.0, 2.0, 3.0] {
        s.frame(vec![Event::PointerMoved(p + Vec2::new(0.0, rows * height))]);
        print(&s, id, &redraw);
        assert_eq!(selection(&s, id), None, "the redraw didn't drop the selection");
    }
    s.frame(vec![btn(p + Vec2::new(0.0, 3.0 * height), false)]);
    s.frames(FADE_IN);
    let text = selection(&s, id).expect("nothing selected");
    assert!(text.contains("world from a terminal\nworking\nhello world from a terminal\n"), "{text:?}");
    assert_eq!(first_item(&s), Some(MenuItem::Copy), "no menu after the drag");
    assert_eq!(sent(&s, id), "");
}

/// With the menu off there is nothing for a right click on the selection to open.
#[test]
fn a_right_click_reaches_the_agent_when_the_menu_is_off() {
    let (mut s, id, _, p) = ssh_agent(Config { selection_menu: false, ..quiet() });
    drag(&mut s, id, p);
    right_click(&mut s, p + Vec2::new(40.0, 0.0));
    let sent = sent(&s, id);
    assert!(sent.starts_with("\x1b[<2;") && sent.ends_with('m'), "{sent:?}");
    assert_eq!(first_item(&s), None);
}

#[test]
fn a_program_that_is_not_an_agent_keeps_the_mouse() {
    let (mut s, id, _, p) = window(quiet(), &["vim"]);
    assert!(!s.app.shows_agent(id));
    drag(&mut s, id, p);
    let sent = sent(&s, id);
    assert!(sent.starts_with("\x1b[<0;"), "no press: {sent:?}");
    assert!(sent.contains("\x1b[<32;"), "no drag: {sent:?}");
    assert!(sent.ends_with('m'), "no release: {sent:?}");
    assert_eq!(selection(&s, id), None);
    assert_eq!(first_item(&s), None);
}

/// Session 3fa91c0e as a host lists it, of `kind` (an agent, or a shell).
fn session(kind: &str) -> nex_host::proto::Session {
    serde_json::from_value(serde_json::json!({
        "id": "3fa91c0e", "kind": kind, "name": "fix", "cwd": "/home/me", "argv": [kind], "pid": 1, "started": 0,
        "last_output": 0, "last_input": 0, "status": "idle"
    }))
    .unwrap()
}

/// A window connected to a host, its pane showing an agent there. With Files as the home tab
/// nothing shows the agents, so the tracker stands still: the host's own list decides.
#[test]
fn a_connected_windows_agent_is_selected_in_with_files_as_home() {
    let (mut s, id, _, p) = window(Config { system_notifications: false, ..quiet() }, &["sleep"]);
    let ctx = s.ctx.clone();
    s.app.toggle_explorer(&ctx);
    s.frames(SETTLE);
    s.app.toggle_explorer(&ctx);
    s.frames(SETTLE);
    assert!(s.app.home_is_files(), "Files isn't the home tab");
    assert!(s.app.frame.term_rects.iter().any(|(t, _)| *t == id), "the terminal isn't showing");

    let host = Arc::new(RemoteHost::offline(Server { host: "nex-test.invalid".into(), port: 22, user: "me".into() }));
    let target = direct_target(&host);
    s.app.connect.host = Some(host.clone());
    let shown = Arc::new(Mutex::new(Some("3fa91c0e".to_string())));
    s.app.panes.terminal_mut(id).unwrap().remote = Some(RemotePane { host, session: shown, keep: true, command: None });
    s.app.track_agents();
    assert!(s.app.ssh.remote_hosts.direct_host(&target).is_some(), "the host isn't watched");
    assert!(!s.app.shows_agent(id), "nothing is known of the host yet");

    let list = |kind| Snapshot { state: State::Live, sessions: vec![session(kind)], ..Default::default() };
    let _ = s.app.ssh.remote_hosts.watch_fake(target.clone(), list("claude"));
    s.app.track_agents();
    assert!(s.app.agents.tracker.agents().is_empty(), "the tracker isn't standing still");
    assert!(s.app.shows_agent(id));
    drag(&mut s, id, p);
    assert_eq!(first_item(&s), Some(MenuItem::Copy), "no menu after the drag");
    assert_eq!(sent(&s, id), "");

    // The agent has gone from the session: what runs there now has the mouse.
    let _ = s.app.ssh.remote_hosts.watch_fake(target, list("shell"));
    assert!(!s.app.shows_agent(id));
}

#[test]
fn selection_menu_off_still_selects_in_an_agent() {
    let (mut s, id, _, p) = ssh_agent(Config { selection_menu: false, ..quiet() });
    drag(&mut s, id, p);
    assert!(selection(&s, id).is_some_and(|t| !t.is_empty()), "the drag didn't select");
    assert_eq!(first_item(&s), None);
}
