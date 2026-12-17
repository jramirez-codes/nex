//! `nex://agent/<host>/<agent-id>` links: opening an agent on a watched host, and every way a
//! link ends in a toast instead.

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
    // A Live host with no agents is forgotten, so "without" lists another one.
    let target = SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let sessions = vec![session(if with_agent { AGENT } else { "deadbeef" })];
    let _wake = h.app.ssh.remote_hosts.watch_fake(target, Snapshot { state, sessions, ..Default::default() });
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
        // Looked at the frame it opens in: the `ssh` in the pane can't reach the fake host,
        // and a pane whose command ended closes a moment later.
        for _ in 0..5 {
            if h.app.launch.link.is_some() {
                h.frames(1);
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
    h.frames(5);
    assert!(h.app.tabs.home_shown(), "the Agents tab is shown");
    assert!(toast(&h).is_some_and(|t| t.contains("No agent 81ed8fb6")), "{:?}", toast(&h));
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

#[test]
fn a_host_that_failed_says_so() {
    let mut h = window();
    watch(&mut h, State::Failed(HostError::Remote("refused".into())), false);
    h.frames(2);
    open(&mut h, "nex://agent/nex-test.invalid/81ed8fb6");
    h.frames(5);
    assert!(toast(&h).is_some_and(|t| t.contains("Couldn't reach")), "{:?}", toast(&h));
    assert!(h.app.launch.link.is_none());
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
