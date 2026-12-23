//! Agents on ssh hosts in the Agents pane: opening one, asking before stopping it, a host that
//! stops answering, and the parent of a `nex-host spawn` helper.

use std::time::{Duration, Instant};

use egui::Vec2;

use crate::agents::model::{AgentKind, Probe, Source, Status, remote_key};
use crate::app::tests::TestApp;
use crate::app::tests::agents::{probe, shell_with_agents_pane};
use crate::config::Config;
use crate::session::PaneKind;

#[test]
fn an_agent_on_an_ssh_host_opens_in_a_new_tab_attached_to_it() {
    let mut h = shell_with_agents_pane();
    let id = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);

    // A detached agent on a host no pane is connected to. Its ssh never gets anywhere (a
    // proxy that just waits), so the tab it opens stays open for the test.
    let opts = vec!["-o".to_string(), "ProxyCommand=sleep 5".to_string()];
    let target = crate::remote::SshTarget { opts, destination: "nex-test.invalid".into() };
    let key = remote_key("nex-test.invalid", "3fa91c0e");
    let detached = Probe {
        pane: key,
        tab: None,
        reported: Some(Status::Working),
        source: Source::Remote { host: "nex-test.invalid".into(), target: target.clone(), session: "3fa91c0e".into(), pane: None, asleep: false },
        ..probe(0, None, AgentKind::CLAUDE, "")
    };
    h.app.agents.tracker.update(vec![detached], Instant::now());
    for width in [1400.0, 420.0] {
        h.screen.x = width;
        h.frames(1);
    }
    h.screen.x = 1400.0;
    assert_eq!(h.app.panes.agents(id).unwrap().selected, Some(key));

    let tabs = h.app.tabs.len();
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Enter, egui::Modifiers::NONE);
    h.frames(1);
    h.frames(1);
    assert_eq!(h.app.tabs.len(), tabs + 1, "opened a tab on it");
    for _ in 0..3 {
        h.frames(1);
    }
    assert_eq!(h.app.tabs.active(), tabs, "and shows it");
    assert!(!h.app.tabs.home_shown());
}

#[test]
fn delete_on_a_running_agent_on_an_ssh_host_asks_before_stopping_it() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let target = crate::remote::SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let key = remote_key("nex-test.invalid", "3fa91c0e");
    let remote = |status| Probe {
        pane: key,
        tab: None,
        reported: Some(status),
        source: Source::Remote { host: "nex-test.invalid".into(), target: target.clone(), session: "3fa91c0e".into(), pane: None, asleep: false },
        title: "Fix the tests".into(),
        ..probe(0, None, AgentKind::CLAUDE, "")
    };

    h.app.agents.tracker.update(vec![remote(Status::Working)], Instant::now());
    h.app.dismiss_agent(key);
    match &h.app.ssh.agent_prompt {
        Some(crate::app::ssh::hosts::AgentPrompt::Stop { session, what, .. }) => {
            assert_eq!(session, "3fa91c0e");
            assert!(what.contains("Fix the tests"), "{what}");
        }
        other => panic!("expected the stop alert, got {other:?}"),
    }
    assert!(h.app.ssh_modal_open(), "the alert takes the keyboard");
    h.frames(1);
    assert!(h.app.ssh.agent_prompt.is_some(), "and stays up until answered");
}

/// A host's watch losing its connection shows at the top of the Agents pane in the frame
/// that watch wakes, not at the next process poll (up to a second later).
#[test]
fn a_host_that_stops_answering_shows_in_the_frame_its_watch_wakes() {
    use crate::remote::host::{HostError, Snapshot, State};
    let mut h = shell_with_agents_pane();
    // The poll isn't due for an hour: only the watch waking can bring the note in.
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let target = crate::remote::SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let lost = Snapshot { state: State::Failed(HostError::Remote("the host stopped answering".into())), ..Default::default() };
    let wake = h.app.ssh.remote_hosts.watch_fake(target, lost);
    h.frames(1);
    assert!(h.app.ssh.agent_notes.is_empty(), "nothing heard yet: {:?}", h.app.ssh.agent_notes);
    wake();
    h.frames(1);
    let notes: Vec<_> = h.app.ssh.agent_notes.iter().map(|n| (n.title.as_str(), n.detail.as_str())).collect();
    assert_eq!(notes, vec![("Not connected", "nex-test.invalid \u{00b7} trying again \u{00b7} the host stopped answering")]);
}

/// A helper `nex-host spawn` started from an agent on an ssh host, as the host lists it (its
/// parent's id from the host's tree): its parent is that agent, whatever either is doing
/// (asleep too), so the pane draws it in its parent's card on a connector
/// (`a_remote_agents_nex_host_child_is_drawn_under_it_on_a_connector`).
#[test]
fn a_nex_host_child_of_an_agent_on_an_ssh_host_has_it_as_its_parent() {
    use crate::remote::host::{Snapshot, State};
    const PARENT: &str = "a1b2c3d4";
    const CHILD: &str = "e5f6a7b8";
    let session = |id: &str, parent: Option<&str>, status: &str| -> nex_host::proto::Session {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "claude", "name": format!("agent {id}"), "cwd": "/", "argv": ["claude"], "pid": 1, "started": 0,
            "last_output": 0, "last_input": 0, "status": status, "parent": parent, "role": parent.map(|_| "demo-helper")
        }))
        .unwrap()
    };
    for (parent_status, child_status) in [("idle", "working"), ("working", "idle"), ("sleeping", "sleeping"), ("idle", "needs_you")] {
        let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
        h.frames(1);
        h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
        let target = crate::remote::SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
        let sessions = vec![session(PARENT, None, parent_status), session(CHILD, Some(PARENT), child_status)];
        let _wake = h.app.ssh.remote_hosts.watch_fake(target, Snapshot { state: State::Live, sessions, ..Default::default() });
        h.app.track_agents();
        let agents = h.app.agents.tracker.agents();
        let (parent, child) = (remote_key("nex-test.invalid", PARENT), remote_key("nex-test.invalid", CHILD));
        let a = agents.iter().find(|a| a.pane == child).unwrap_or_else(|| panic!("{child_status}: the child is listed"));
        assert_eq!(a.team.parent, Some(parent), "{parent_status}/{child_status}: its parent, from the host's tree");
        assert_eq!(a.team.role.as_deref(), Some("demo-helper"));
        assert!(agents.iter().any(|a| a.pane == parent && a.team.parent.is_none()), "its parent is listed, at the top");
    }
}

/// A message one agent on an ssh host sends another, as the host's next report has it, is
/// one event between their cards. They're forgotten once nothing shows the agents.
#[test]
fn a_message_between_agents_on_an_ssh_host_is_an_event() {
    use crate::remote::host::{Snapshot, State};
    const PARENT: &str = "a1b2c3d4";
    const CHILD: &str = "e5f6a7b8";
    let session = |id: &str, parent: Option<&str>| -> nex_host::proto::Session {
        serde_json::from_value(serde_json::json!({
            "id": id, "kind": "claude", "name": format!("agent {id}"), "cwd": "/", "argv": ["claude"], "pid": 1, "started": 0,
            "last_output": 0, "last_input": 0, "status": "working", "parent": parent
        }))
        .unwrap()
    };
    let snapshot = |mail: serde_json::Value| Snapshot {
        state: State::Live,
        sessions: vec![session(PARENT, None), session(CHILD, Some(PARENT))],
        mail: serde_json::from_value(mail).unwrap(),
        updated: Some(Instant::now()),
        ..Default::default()
    };
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let target = crate::remote::SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let _wake = h.app.ssh.remote_hosts.watch_fake(target.clone(), snapshot(serde_json::json!([])));
    h.app.track_agents();
    assert_eq!(h.app.agents.traffic.events().count(), 0);

    let task = serde_json::json!([{"id": "m1", "from": PARENT, "to": CHILD, "kind": "task", "sent": 1}]);
    let _wake = h.app.ssh.remote_hosts.watch_fake(target, snapshot(task));
    h.app.track_agents();
    let ways: Vec<_> = h.app.agents.traffic.events().map(|e| (e.from, e.to)).collect();
    assert_eq!(ways, [(remote_key("nex-test.invalid", PARENT), remote_key("nex-test.invalid", CHILD))]);

    // With Files as the home tab and no Agents pane, nothing shows the agents.
    let ctx = h.ctx.clone();
    for _ in 0..2 {
        h.app.toggle_explorer(&ctx);
        h.frames(30);
    }
    assert!(h.app.home_is_files() && !h.app.panes.has(PaneKind::Agents));
    h.app.track_agents();
    assert_eq!(h.app.agents.traffic.events().count(), 0);
}
