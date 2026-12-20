//! `nex://agent/<host>/<agent-id>` links: opening an agent on a watched host, and every way a
//! link ends in a toast instead.

use std::time::Instant;

use egui::Vec2;

use super::TestApp;
use crate::config::Config;
use crate::remote::SshTarget;
use crate::remote::host::{HostError, Snapshot, State};

const AGENT: &str = "81ed8fb6";

/// A desktop window that has run its first frame.
fn window() -> TestApp {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h
}

/// A session of `nex-host` with `id`, as it reports it.
fn session(id: &str) -> nex_host::proto::Session {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": "claude", "name": id, "cwd": "/", "argv": ["claude"], "pid": 1, "started": 0,
        "last_output": 0, "last_input": 0, "status": "idle"
    }))
    .unwrap()
}

/// Watch `nex-test.invalid` as a fake host in `state`, with the agent `AGENT` when `with_agent`.
fn watch(h: &mut TestApp, state: State, with_agent: bool) {
    watch_at(h, state, with_agent, None);
}

/// As [`watch`], with the host's list sent at `updated` (watching it again replaces the list).
fn watch_at(h: &mut TestApp, state: State, with_agent: bool, updated: Option<Instant>) {
    // A Live host with no agents is forgotten, so "without" lists another one.
    let target = SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let sessions = vec![session(if with_agent { AGENT } else { "deadbeef" })];
    let _wake = h.app.ssh.remote_hosts.watch_fake(target, Snapshot { state, sessions, updated, ..Default::default() });
}

/// What the toast says, if one is up.
fn toast(h: &TestApp) -> Option<String> {
    h.app.chrome.toast.as_ref().map(|t| t.text().to_string())
}

fn open(h: &mut TestApp, link: &str) {
    let ctx = h.ctx.clone();
    h.app.open_link(&ctx, link);
}

#[test]
fn a_bad_link_says_so() {
    for text in ["nex://agent/nex-test.invalid", "https://example.com"] {
        let mut h = window();
        open(&mut h, text);
        h.frames(2);
        assert!(toast(&h).is_some_and(|t| t.contains("Can't open that link")), "{text}: {:?}", toast(&h));
        assert!(h.app.launch.link.is_none());
    }
    let mut h = window();
    open(&mut h, "nex://agent/nex-test.invalid");
    assert!(toast(&h).unwrap().contains("agent"));
}

#[test]
fn a_host_that_is_not_a_destination_says_so() {
    for text in
        ["nex://agent/@devbox/81ed8fb6", "nex://agent/devbox:2222/81ed8fb6", "nex://agent/jr@devbox:0/81ed8fb6", "nex://agent/jr@devbox:abc/81ed8fb6"]
    {
        let mut h = window();
        open(&mut h, text);
        assert!(toast(&h).is_some_and(|t| t.contains("Can't open that link")), "{text}: {:?}", toast(&h));
        assert!(h.app.launch.link.is_none(), "{text}");
    }
}

#[test]
fn opens_the_agent_from_the_files_tab() {
    let mut h = window();
    h.app.toggle_explorer(&h.ctx);
    h.frames(1);
    assert!(h.app.home_is_files());
    h.app.cfg.system_notifications = false;
    watch(&mut h, State::Live, true);
    h.frames(2);
    let tabs = h.app.tabs.len();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    // Only the link's handling, as in `opens_the_agent`.
    for _ in 0..5 {
        if h.app.launch.link.is_some() {
            h.pass(|app, ctx| app.handle_links(ctx));
        }
    }
    assert!(h.app.launch.link.is_none());
    assert_eq!(toast(&h), None);
    assert_eq!(h.app.tabs.len(), tabs + 1);
}

#[test]
fn a_link_to_this_device_says_so() {
    let mut h = window();
    open(&mut h, "nex://agent/local/81ed8fb6");
    h.frames(2);
    assert!(toast(&h).is_some_and(|t| t.contains("this device")));
    assert!(h.app.launch.link.is_none());
}

#[test]
fn an_unknown_host_says_so() {
    let mut h = window();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(2);
    assert!(toast(&h).is_some_and(|t| t.contains("No host")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
}

#[test]
fn opens_the_agent() {
    for link in ["nex://agent/nex-test.invalid/81ed8fb6", "nex://agent/nex-test%2Einvalid/81ED8FB6"] {
        let mut h = window();
        watch(&mut h, State::Live, true);
        h.frames(2);
        let tabs = h.app.tabs.len();
        let before = h.app.focused_pane();
        open(&mut h, link);
        // Only the link's handling, no full frames: the `ssh` in the new pane can't reach the
        // fake host, and a frame that sees its command end closes the pane (on a busy machine,
        // the very frame that opened it).
        for _ in 0..5 {
            if h.app.launch.link.is_some() {
                h.pass(|app, ctx| app.handle_links(ctx));
            }
        }
        assert!(h.app.launch.link.is_none(), "{link}: still pending");
        assert_eq!(toast(&h), None, "{link}");
        assert_eq!(h.app.tabs.len(), tabs + 1, "{link}: a pane for the agent");
        assert!(h.app.focused_pane().is_some_and(|p| Some(p) != before), "{link}: the new pane is the focused one");
    }
}

#[test]
fn an_unknown_agent_says_so() {
    let mut h = window();
    watch(&mut h, State::Live, false);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    // The host's next list (one comes at least every 15 s) still hasn't got it.
    watch_at(&mut h, State::Live, false, Some(Instant::now()));
    h.frames(5);
    assert!(h.app.tabs.home_shown(), "the Agents tab is shown");
    assert!(toast(&h).is_some_and(|t| t.contains("No agent 81ed8fb6")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
}

/// A link to an agent that just started (its notification tapped at once): the host's list
/// from before the link hasn't got it yet, so the link waits for a newer one.
#[test]
fn waits_for_a_list_newer_than_the_link() {
    let mut h = window();
    watch_at(&mut h, State::Live, false, Some(Instant::now()));
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(5);
    assert!(h.app.launch.link.is_some(), "the list is older than the link");
    assert_eq!(toast(&h), None);
    let tabs = h.app.tabs.len();
    watch_at(&mut h, State::Live, true, Some(Instant::now()));
    // Looked at the frame it opens in, as in `opens_the_agent`: the pane's `ssh` can't reach
    // the fake host, and a pane whose command ended closes a moment later.
    for _ in 0..5 {
        if h.app.launch.link.is_some() {
            h.frames(1);
        }
    }
    assert!(h.app.launch.link.is_none(), "still pending");
    assert_eq!(toast(&h), None);
    assert_eq!(h.app.tabs.len(), tabs + 1, "a pane for the agent");
}

/// A live host that sends no newer list: the link gives up after the wait, saying the agent
/// isn't there.
#[test]
fn a_live_host_without_a_newer_list_gives_up() {
    let mut h = window();
    watch(&mut h, State::Live, false);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(5);
    assert!(h.app.launch.link.is_some());
    h.t += 25.0;
    h.frames(1);
    assert!(toast(&h).is_some_and(|t| t.contains("No agent 81ed8fb6")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
}

/// With `ssh-agents = false` there is no list to look in: the link says so at once.
#[test]
fn agent_watching_off_says_so() {
    let cfg = Config { ssh_agents: false, ..Config::default() };
    let mut h = TestApp::new(cfg, Vec2::new(1400.0, 800.0));
    h.frames(1);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(1);
    assert!(toast(&h).is_some_and(|t| t.contains("ssh-agents = false")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
}

#[test]
fn waits_for_a_host_still_connecting_then_gives_up() {
    let mut h = window();
    watch(&mut h, State::Connecting, false);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(5);
    assert!(h.app.launch.link.is_some());
    assert_eq!(toast(&h), None);
    h.t += 25.0;
    h.frames(1);
    assert!(toast(&h).is_some_and(|t| t.contains("didn't list its agents in time")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
}

/// A host whose watch failed and will try again (after a pause): waited for as one still
/// connecting, then given up on with the reason.
#[test]
fn a_host_that_failed_is_waited_for_then_says_so() {
    let mut h = window();
    watch(&mut h, State::Failed(HostError::Remote("refused".into())), false);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(5);
    assert!(h.app.launch.link.is_some(), "the watch tries again: waited for");
    assert_eq!(toast(&h), None);
    // The retry worked: the agent opens.
    watch(&mut h, State::Live, true);
    for _ in 0..5 {
        if h.app.launch.link.is_some() {
            h.frames(1);
        }
    }
    assert!(h.app.launch.link.is_none() && toast(&h).is_none(), "opened after the retry: {:?}", toast(&h));

    let mut h = window();
    watch(&mut h, State::Failed(HostError::Remote("refused".into())), false);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(2);
    h.t += 25.0;
    h.frames(1);
    assert!(toast(&h).is_some_and(|t| t.contains("Couldn't reach") && t.contains("refused")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
}

/// A host that needs a login nex can't give, or has no nex-host for its system: nothing
/// changes by waiting, so the link says so at once.
#[test]
fn a_host_that_cannot_be_watched_says_so_at_once() {
    for error in [HostError::Remote(crate::remote::RemoteError::NeedsLogin), HostError::Unsupported("Plan9 mips".into())] {
        let mut h = window();
        watch(&mut h, State::Failed(error.clone()), false);
        h.frames(2);
        open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
        h.frames(2);
        assert!(toast(&h).is_some_and(|t| t.contains("Couldn't reach")), "{error:?}: {:?}", toast(&h));
        assert!(h.app.launch.link.is_none());
    }
}

#[test]
fn a_new_link_replaces_a_pending_one() {
    let mut h = window();
    watch(&mut h, State::Connecting, true);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/ffffffff");
    h.frames(3);
    assert!(h.app.launch.link.is_some());
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(5);
    assert!(h.app.launch.link.is_none());
    assert_eq!(toast(&h), None);
    assert!(h.app.focused_pane().is_some());
}

/// A thin client whose connect screen is filled in for `jr@nex-test.invalid` and waits for the
/// tap (it never logs in: tests drive the screen's state).
fn thin_client() -> TestApp {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.app.connect = crate::app::connect::Connect::new(true, None);
    h.app.connect.fake_form("nex-test.invalid", "jr");
    h.frames(1);
    h
}

/// One pass of the link's handling, without drawing (nothing else may start a login).
fn advance(h: &mut TestApp) {
    h.pass(|app, ctx| app.handle_links(ctx));
}

fn asked(h: &TestApp) -> bool {
    h.app.launch.link.as_ref().is_some_and(|p| p.asked_connect)
}

#[test]
fn a_failed_login_drops_the_link() {
    let mut h = thin_client();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    advance(&mut h);
    assert!(asked(&h));
    h.app.connect.fake_connecting();
    advance(&mut h);
    h.app.connect.fake_login_ended(false, Some(("no route".into(), true)));
    advance(&mut h);
    assert!(h.app.launch.link.is_none());
    assert!(toast(&h).is_some_and(|t| t.contains("Couldn't connect")), "{:?}", toast(&h));
}

#[test]
fn a_login_asking_for_the_password_keeps_the_link() {
    let mut h = thin_client();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    advance(&mut h);
    h.app.connect.fake_connecting();
    advance(&mut h);
    h.app.connect.fake_login_ended(true, Some(("Enter your password.".into(), false)));
    advance(&mut h);
    assert!(h.app.launch.link.is_some());
    assert_eq!(toast(&h), None);
}

/// A link that comes while a login is under way takes that login as its own: it doesn't point
/// the form elsewhere (then or every frame after), and when the login ends without
/// connecting (here, the trust prompt turned down) the link ends with it, rather than coming
/// back to start another.
#[test]
fn a_link_during_a_login_follows_that_login() {
    let mut h = thin_client();
    h.app.connect.fake_connecting();
    open(&mut h, "nex://agent/ann@work/81ed8fb6");
    for _ in 0..3 {
        advance(&mut h);
    }
    let pending = h.app.launch.link.clone().expect("pending");
    assert!(pending.asked_connect && pending.login_seen, "the login under way is the link's own");
    assert_eq!(h.app.connect.form(), ("nex-test.invalid", "jr", "22", false), "the form isn't touched");
    // The trust prompt is turned down: back to the form, not connected.
    h.app.connect.fake_login_ended(false, None);
    advance(&mut h);
    assert!(h.app.launch.link.is_none(), "ended with the login");
    assert!(toast(&h).is_some_and(|t| t.contains("Couldn't connect")), "{:?}", toast(&h));
    for _ in 0..3 {
        advance(&mut h);
    }
    assert_eq!(h.app.connect.form(), ("nex-test.invalid", "jr", "22", false), "no new login for the link");
    assert!(!h.app.connect.logging_in());
}

#[test]
fn a_link_to_another_host_fills_the_form_without_logging_in() {
    let mut h = thin_client();
    open(&mut h, "nex://agent/ann@work/81ed8fb6");
    h.frames(3);
    assert_eq!(h.app.connect.form(), ("work", "ann", "22", false));
    assert!(!h.app.connect.is_connecting());
    assert!(h.app.launch.link.is_some());
    assert_eq!(toast(&h), None);
}

#[test]
fn no_repaints_while_waiting_on_the_form() {
    let mut h = thin_client();
    open(&mut h, "nex://agent/ann@work/81ed8fb6");
    // Long enough for the connect screen's own animations to end.
    h.frames(400);
    assert!(h.app.launch.link.is_some());
    let out = h.frame(Vec::new());
    let delay = out.viewport_output.values().map(|v| v.repaint_delay).min().unwrap();
    assert!(delay > std::time::Duration::from_millis(500), "repaints in {delay:?}");
}

#[test]
fn a_wrong_password_keeps_the_link() {
    let mut h = thin_client();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    advance(&mut h);
    h.app.connect.fake_connecting();
    advance(&mut h);
    h.app.connect.fake_login_ended(true, Some(("Wrong password.".into(), true)));
    advance(&mut h);
    assert!(h.app.launch.link.is_some());
    assert_eq!(toast(&h), None);
}

#[test]
fn a_wrong_password_after_changing_the_host_drops_the_link() {
    let mut h = thin_client();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    advance(&mut h);
    h.app.connect.fake_connecting();
    advance(&mut h);
    // The user edited the form to another host before the login failed.
    h.app.connect.fake_form("elsewhere.invalid", "jr");
    h.app.connect.fake_login_ended(true, Some(("Wrong password.".into(), true)));
    advance(&mut h);
    assert!(h.app.launch.link.is_none());
    assert!(toast(&h).is_some_and(|t| t.contains("Couldn't connect")), "{:?}", toast(&h));
}

/// Connected, but the shell ended at once and the connect screen is back with no tabs
/// (`App::replace_ended_tab`): the link says so instead of waiting on nothing.
#[test]
fn a_link_with_no_tab_after_the_shell_ended_says_so() {
    let mut h = thin_client();
    let server = crate::remote::ssh::Server { host: "nex-test.invalid".into(), port: 22, user: "jr".into() };
    h.app.connect.host = Some(std::sync::Arc::new(crate::remote::ssh::host::RemoteHost::offline(server)));
    assert!(h.app.tabs.is_empty());
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    advance(&mut h);
    assert!(h.app.launch.link.is_none(), "not left pending");
    assert!(toast(&h).is_some_and(|t| t.contains("ended")), "{:?}", toast(&h));
}

/// A list newer than the link that has the id, which the tracker doesn't show (here: a shell,
/// not an agent; in a race, a list newer than the tracker's): not "No agent" until the wait
/// is over.
#[test]
fn a_listed_session_the_tracker_lacks_is_waited_for() {
    let mut h = window();
    let target = SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let mut shell = session(AGENT);
    shell.kind = "bash".into();
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    let snapshot = Snapshot { state: State::Live, sessions: vec![shell, session("deadbeef")], updated: Some(Instant::now()), ..Default::default() };
    let _wake = h.app.ssh.remote_hosts.watch_fake(target, snapshot);
    h.frames(5);
    assert!(h.app.launch.link.is_some(), "listed by the host: waited for");
    assert_eq!(toast(&h), None);
    h.t += 25.0;
    h.frames(1);
    assert!(toast(&h).is_some_and(|t| t.contains("No agent 81ed8fb6")), "{:?}", toast(&h));
}

/// A thin client connected to `jr@devbox.example.ts.net`, which also calls itself `DevBox`
/// and has the address `100.64.0.7`, with one shell open and the host's agents listed (the
/// agent `AGENT` among them, in no pane).
#[cfg(unix)]
fn connected_thin_client() -> TestApp {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.app.connect = crate::app::connect::Connect::new(true, None);
    let server = crate::remote::ssh::Server { host: "devbox.example.ts.net".into(), port: 22, user: "jr".into() };
    let mut host = crate::remote::ssh::host::RemoteHost::offline(server);
    host.names = vec!["DevBox".into(), "100.64.0.7".into()];
    let host = std::sync::Arc::new(host);
    h.app.connect.host = Some(host.clone());
    h.pass(|app, ctx| app.new_tab(ctx, None, None));
    assert_eq!(h.app.tabs.len(), 1, "the shell's tab");
    // The host's own watch, set up as the first tracking does, which a fake then stands in for.
    h.app.ssh.remote_hosts.sync(&std::collections::HashSet::new(), Some(&host), true);
    let target = crate::app::ssh::hosts::direct_target(&host);
    let snapshot = Snapshot { state: State::Live, sessions: vec![session(AGENT)], updated: Some(Instant::now()), ..Default::default() };
    std::mem::forget(h.app.ssh.remote_hosts.watch_fake(target, snapshot));
    h.frames(2);
    h
}

/// A link to an agent on the host a thin client is connected to, naming the host by any of
/// its names, does what tapping the agent's card does: a new tab, focused, with a pane
/// attached to the agent's session (kept running when the pane closes).
#[cfg(unix)]
#[test]
fn a_thin_client_opens_the_agent_by_any_name_of_its_host() {
    for host in ["devbox", "DEVBOX", "devbox.example.ts.net", "100.64.0.7", "jr@devbox", "jr@100.64.0.7"] {
        let mut h = connected_thin_client();
        let tabs = h.app.tabs.len();
        open(&mut h, &format!("nex://agent/{host}/{AGENT}?from=widget"));
        for _ in 0..5 {
            if h.app.launch.link.is_some() {
                h.frames(1);
            }
        }
        assert_eq!(toast(&h), None, "{host}");
        assert!(h.app.launch.link.is_none(), "{host}: still pending");
        assert_eq!(h.app.tabs.len(), tabs + 1, "{host}: a tab for the agent");
        let pane = h.app.focused_pane().expect("a focused pane");
        let remote = h.app.panes.terminal(pane).and_then(|t| t.remote.as_ref()).expect("a pane on the host");
        assert_eq!(remote.session.lock().unwrap().as_deref(), Some(AGENT), "{host}: attached to the agent");
        assert!(remote.keep, "{host}: closing it only detaches");
    }
}

/// A link naming another machine says so (and doesn't leave nex as it was, silently).
#[cfg(unix)]
#[test]
fn a_thin_client_link_to_another_host_says_so() {
    let mut h = connected_thin_client();
    open(&mut h, &format!("nex://agent/otherbox/{AGENT}"));
    h.frames(1);
    assert!(h.app.launch.link.is_none());
    assert!(toast(&h).is_some_and(|t| t.contains("not otherbox")), "{:?}", toast(&h));
}

/// A cold start with a saved profile: its form is about to log in by itself. A link to
/// another host fills the form for that host and waits for the tap, rather than riding the
/// saved host's login (README check 4); a link to the saved host lets that login go on.
#[test]
fn a_cold_start_link_to_another_host_than_the_saved_one_fills_the_form() {
    let mut h = thin_client();
    h.app.connect.fake_saved_profile("nex-test.invalid", "jr");
    open(&mut h, "nex://agent/ann@work/81ed8fb6");
    advance(&mut h);
    let pending = h.app.launch.link.clone().expect("pending");
    assert!(pending.asked_connect && !pending.login_seen, "the saved host's login isn't the link's");
    assert_eq!(h.app.connect.form(), ("work", "ann", "22", false), "filled for the link's host, waiting for the tap");
    assert!(!h.app.connect.logging_in());

    let mut h = thin_client();
    h.app.connect.fake_saved_profile("nex-test.invalid", "jr");
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    advance(&mut h);
    assert!(asked(&h));
    assert_eq!(h.app.connect.form(), ("nex-test.invalid", "jr", "22", true), "the saved host's own login goes on");
}

/// Clear terminal `id` and print `text` on its first line, as the program in it would.
fn print(h: &mut TestApp, id: crate::pane::PaneId, text: &str) {
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    let t = h.app.panes.terminal(id).unwrap();
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    parser.advance(&mut *t.term.lock(), format!("\x1b[2J\x1b[H{text}").as_bytes());
}

/// `n` frames with Ctrl held and the pointer at `pos`.
fn hover(h: &mut TestApp, pos: egui::Pos2, n: usize) {
    for _ in 0..n {
        let mut input = h.input(vec![egui::Event::PointerMoved(pos)]);
        input.modifiers = egui::Modifiers::COMMAND;
        h.frame_with(input);
    }
}

/// Ctrl+hover over a URL looks it up once, not on every frame: again only when the hovered
/// cell moves or the terminal's contents change.
#[test]
fn hovering_the_same_cell_looks_the_link_up_once() {
    use crate::app::input::mouse::LINK_LOOKUPS;
    // A program that stays quiet, so no output of its own changes the terminal meanwhile.
    let cfg = Config { command: Some("sleep 1000".into()), ..Default::default() };
    let mut h = TestApp::new(cfg, Vec2::new(1400.0, 800.0));
    h.frames(5);
    let (id, rect) = h.terminal();
    print(&mut h, id, "see https://example.com/x");
    h.frames(3);
    let m = h.app.pane_metrics(id);
    let at = |col: f32| egui::Pos2::new(rect.left() + (col + 0.5) * m.width, rect.top() + 0.5 * m.height);
    let uri = |h: &TestApp| h.app.input.hover_link.as_ref().map(|(_, l)| l.uri.clone());
    let lookups = || LINK_LOOKUPS.with(|n| n.get());

    let before = lookups();
    hover(&mut h, at(10.0), 10);
    assert_eq!(lookups() - before, 1, "one lookup for ten frames over the same cell");
    assert_eq!(uri(&h).as_deref(), Some("https://example.com/x"));

    hover(&mut h, at(12.0), 10);
    assert_eq!(lookups() - before, 2, "a new cell is looked up");
    assert_eq!(uri(&h).as_deref(), Some("https://example.com/x"));

    h.app.panes.terminal_mut(id).unwrap().generation += 1;
    hover(&mut h, at(12.0), 10);
    assert_eq!(lookups() - before, 3, "new output is looked up");

    // A narrower window reflows the grid without any output: looked up again.
    let cols = h.app.panes.terminal(id).unwrap().size().cols;
    h.screen.x -= 200.0;
    hover(&mut h, at(12.0), 10);
    assert!(h.app.panes.terminal(id).unwrap().size().cols < cols, "the grid didn't shrink");
    assert_eq!(lookups() - before, 4, "a resized grid is looked up");
    assert_eq!(uri(&h).as_deref(), Some("https://example.com/x"));

    hover(&mut h, at(1.0), 2);
    assert_eq!(uri(&h), None, "no link over plain text");
}
