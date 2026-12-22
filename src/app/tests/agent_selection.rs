//! An agent takes the mouse, yet a mouse selects in its pane: a drag or a double click selects
//! and shows the edit menu (as does a right click on the selection), and only a plain click
//! reaches the program. A program that isn't an agent gets the mouse as before.

use std::time::{Duration, Instant};

use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};

use crate::agents::model::{AgentKind, Probe, Source, Status, remote_key};
use crate::app::tests::{DESKTOP, TestApp};
use crate::config::Config;
use crate::pane::PaneId;
use crate::platform::ProcInfo;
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

#[test]
fn hovering_with_the_menu_open_reports_no_motion() {
    let (mut s, id, r, p) = ssh_agent(quiet());
    drag(&mut s, id, p);
    assert!(first_item(&s).is_some());
    let away = Pos2::new(r.right() - 40.0, r.bottom() - 40.0);
    assert_eq!(hover(&mut s, id, away), "");

    s.app.close_edit_menu(false);
    s.frames(FADE_IN);
    assert!(hover(&mut s, id, p).starts_with("\x1b[<35;"), "motion isn't reported once the menu is gone");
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

#[test]
fn a_thin_clients_agent_is_selected_in_too() {
    let (mut s, id, _, p) = window(quiet(), &["sleep"]);
    assert!(!s.app.shows_agent(id));
    let now = Instant::now();
    let target = crate::remote::SshTarget { opts: Vec::new(), destination: "nex-test.invalid".into() };
    let listed = Probe {
        pane: remote_key("nex-test.invalid", "3fa91c0e"),
        tab: None,
        kind: AgentKind::CLAUDE,
        title: String::new(),
        mark: None,
        cwd: None,
        session_name: None,
        session_status: None,
        attention: false,
        last_output: now,
        last_input: now,
        source: Source::Remote { host: "nex-test.invalid".into(), target, session: "3fa91c0e".into(), pane: Some(id), asleep: false },
        reported: Some(Status::Working),
        team: Default::default(),
    };
    s.app.agents.tracker.update(vec![listed], now);
    assert!(s.app.shows_agent(id));
    drag(&mut s, id, p);
    assert_eq!(first_item(&s), Some(MenuItem::Copy), "no menu after the drag");
    assert_eq!(sent(&s, id), "");
}

#[test]
fn selection_menu_off_still_selects_in_an_agent() {
    let (mut s, id, _, p) = ssh_agent(Config { selection_menu: false, ..quiet() });
    drag(&mut s, id, p);
    assert!(selection(&s, id).is_some_and(|t| !t.is_empty()), "the drag didn't select");
    assert_eq!(first_item(&s), None);
}
