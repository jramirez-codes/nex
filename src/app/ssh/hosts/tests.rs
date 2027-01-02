//! Tests for watching ssh hosts: the watched set and its jobs, the notices and the saved file.

use serde_json::json;

use super::*;
use crate::app::ssh::hosts::notes::{host_note, reason};
use crate::app::ssh::hosts::saved::{from_json, to_json};
use crate::ui::overlays::notice::Tone;

#[test]
fn a_not_connected_reason_drops_what_the_notice_says() {
    assert_eq!(reason("Not connected to devbox: connection refused", "devbox"), "connection refused");
    assert_eq!(reason("Not connected to devbox:", "devbox"), "");
    assert_eq!(reason("connection refused", "devbox"), "connection refused");
    // Another host's message is kept whole.
    assert_eq!(reason("Not connected to prod: timed out", "devbox"), "Not connected to prod: timed out");
}

#[test]
fn finds_a_pane_host_that_wants_a_password() {
    let (devbox, prod) = (SshTarget { opts: vec![], destination: "devbox".into() }, SshTarget { opts: vec![], destination: "prod".into() });
    let mut hosts = Hosts::default();
    let failed = Snapshot { state: State::Failed(HostError::Remote(RemoteError::NeedsLogin)), ..Default::default() };
    hosts.watches.insert(devbox.clone(), Watch::fake(failed.clone()));
    hosts.watches.insert(prod.clone(), Watch::fake(Snapshot { state: State::Live, ..Default::default() }));
    assert_eq!(hosts.needs_login(&HashSet::from([devbox.clone(), prod.clone()])), Some(&devbox));
    // Only hosts a pane is on: that pane's login is the one to share.
    assert_eq!(hosts.needs_login(&HashSet::from([prod])), None);
}

/// What the shell reported comes first, then the directory of the agent the pane shows,
/// then nothing.
#[test]
fn pane_dir_falls_back_to_the_agents_directory() {
    let devbox = SshTarget { opts: vec![], destination: "devbox".into() };
    let agent: nex_host::proto::Session = serde_json::from_value(json!({
        "id": "a1", "kind": "claude", "name": "fix", "cwd": "/home/me/src/app", "argv": ["claude"], "pid": 1, "started": 0,
        "last_output": 0, "last_input": 0, "status": "idle"
    }))
    .unwrap();
    let mut hosts = Hosts::default();
    hosts.watches.insert(
        devbox.clone(),
        Watch::fake(Snapshot { state: State::Live, sessions: vec![agent], home: Some("/home/me".into()), ..Default::default() }),
    );
    let showing = |id: &str| Some((devbox.clone(), id.to_string()));

    assert_eq!(hosts.pane_dir(Some("/srv".into()), || showing("a1")), Some("/srv".into()), "OSC 7 first");
    assert_eq!(hosts.pane_dir(None, || showing("a1")), Some("/home/me/src/app".into()), "absolute, not ~/src/app");
    assert_eq!(hosts.pane_dir(None, || showing("gone")), None);
    assert_eq!(hosts.pane_dir(None, || Some((SshTarget { opts: vec![], destination: "prod".into() }, "a1".into()))), None, "only that host's");
    assert_eq!(hosts.pane_dir(None, || None), None);
}

#[test]
fn a_finished_job_comes_back_once() {
    let mut hosts = Hosts::default();
    hosts.spawn("test", || Done::Stop("devbox".into(), Ok(())));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut done = loop {
        let done = hosts.jobs.poll();
        if !done.is_empty() {
            break done;
        }
        assert!(std::time::Instant::now() < deadline, "the job never finished");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!(done.len(), 1);
    assert!(matches!(done.pop(), Some(((), Some(Done::Stop(h, Ok(()))))) if h == "devbox"));
    assert!(hosts.jobs.poll().is_empty());
}

#[test]
fn remembered_hosts_round_trip() {
    let hosts = vec![
        SshTarget { opts: vec![], destination: "devbox".into() },
        SshTarget { opts: vec!["-p".into(), "2222".into(), "-J".into(), "jump".into()], destination: "me@gpu".into() },
    ];
    let declined = vec![SshTarget { opts: vec![], destination: "prod".into() }];
    assert_eq!(from_json(&to_json(&hosts, &declined)), (hosts.clone(), declined));
    assert_eq!(from_json(r#"{"hosts":[{"destination":"devbox","opts":[]}]}"#), (hosts[..1].to_vec(), vec![]), "older files");
    assert_eq!(from_json("not json"), (vec![], vec![]));
    assert_eq!(from_json(r#"{"hosts":[{"destination":"-oProxyCommand=x","opts":[]}]}"#).0, vec![]);
}

fn target(name: &str) -> SshTarget {
    SshTarget { opts: vec![], destination: name.into() }
}

fn session(id: &str) -> nex_host::proto::Session {
    serde_json::from_value(json!({
        "id": id, "kind": "claude", "name": "fix", "cwd": "/home/me/src/app", "argv": ["claude"], "pid": 1, "started": 0,
        "last_output": 0, "last_input": 0, "status": "idle"
    }))
    .unwrap()
}

#[test]
fn visits_hosts_in_destination_order() {
    let mut hosts = Hosts::default();
    for (name, state) in
        [("prod.example", State::Live), ("devbox", State::Connecting), ("mid", State::Failed(HostError::Remote(RemoteError::NeedsLogin)))]
    {
        hosts.watches.insert(target(name), Watch::fake(Snapshot { state, ..Default::default() }));
    }
    let mut seen = Vec::new();
    hosts.for_each_snapshot(|t, s| seen.push((t.clone(), s.state.clone())));
    let names: Vec<_> = seen.iter().map(|(t, _)| t.destination.as_str()).collect();
    assert_eq!(names, ["devbox", "mid", "prod.example"]);
}

#[test]
fn visiting_copies_no_sessions() {
    let mut hosts = Hosts::default();
    let devbox = target("devbox");
    hosts
        .watches
        .insert(devbox.clone(), Watch::fake(Snapshot { state: State::Live, sessions: vec![session("a1"), session("a2")], ..Default::default() }));
    let direct = hosts.watches[&devbox].with_snapshot(|s| s.sessions.as_ptr());
    let mut visited = None;
    hosts.for_each_snapshot(|_, s| visited = Some(s.sessions.as_ptr()));
    assert_eq!(visited, Some(direct));
    assert_eq!(hosts.with_snapshot_of(&devbox, |s| s.sessions.as_ptr()), Some(direct));
}

#[test]
fn reads_one_host_in_place() {
    let mut hosts = Hosts::default();
    hosts.watches.insert(target("devbox"), Watch::fake(Snapshot { state: State::Live, sessions: vec![session("a1")], ..Default::default() }));
    assert_eq!(hosts.with_snapshot_of(&target("devbox"), |s| (s.state.clone(), s.sessions.len())), Some((State::Live, 1)));
    assert_eq!(hosts.with_snapshot_of(&target("other"), |s| s.sessions.len()), None);
}

fn note(state: State, daemon_version: Option<&str>, sharing: bool) -> Option<(String, String, Tone)> {
    let s = Snapshot { state, daemon_version: daemon_version.map(Into::into), ..Default::default() };
    host_note(&target("devbox"), &s, sharing).map(|n| (n.title.to_string(), n.detail, n.tone))
}

#[test]
fn a_note_per_state() {
    let login = || State::Failed(HostError::Remote(RemoteError::NeedsLogin));
    let other = |e: &str| State::Failed(HostError::Remote(RemoteError::Other(e.into())));
    let expect = |title: &str, detail: &str, tone| Some((title.to_string(), detail.to_string(), tone));
    assert_eq!(note(login(), None, true), expect("Password needed", "devbox \u{00b7} exit and ssh back in to share the login", Tone::Warning));
    assert_eq!(note(login(), None, false), expect("Password needed", "devbox \u{00b7} its agents can't be shown", Tone::Warning));
    assert_eq!(
        note(State::Failed(HostError::Unsupported("plan9".into())), None, false),
        expect("Not supported", "devbox \u{00b7} no helper for plan9", Tone::Warning)
    );
    assert_eq!(
        note(other("Not connected to devbox: connection refused"), None, false),
        expect("Not connected", "devbox \u{00b7} trying again \u{00b7} connection refused", Tone::Warning)
    );
    assert_eq!(note(other("Not connected to devbox:"), None, false), expect("Not connected", "devbox \u{00b7} trying again", Tone::Warning));
    assert_eq!(
        note(State::Live, Some("nex-host 0.1.0 (protocol 1)"), false),
        expect("Update waiting", "devbox \u{00b7} switches over when its agents finish", Tone::Info)
    );
    assert_eq!(note(State::Live, None, false), None);
    assert_eq!(note(State::Connecting, None, false), None);
}

/// Run with `--ignored --nocapture`: what looking at every host costs.
#[test]
#[ignore]
fn measure_visitor() {
    let mut hosts = Hosts::default();
    for name in ["devbox", "prod.example", "gpu.example", "build.example"] {
        let sessions = (0..500).map(|i| session(&format!("s{i}"))).collect();
        hosts.watches.insert(target(name), Watch::fake(Snapshot { state: State::Live, sessions, ..Default::default() }));
    }
    let mut live = 0;
    let start = std::time::Instant::now();
    for _ in 0..1_000 {
        hosts.for_each_snapshot(|_, s| live += usize::from(s.state == State::Live));
    }
    println!("for_each_snapshot: {:?} (live {live})", start.elapsed());
}

#[test]
fn a_sub_agent_that_cant_start_is_an_alert_and_no_tab() {
    let mut h = crate::app::tests::TestApp::new(crate::config::Config::default(), egui::Vec2::new(1400.0, 800.0));
    h.frames(1);
    let tabs = h.app.tabs.len();
    h.app.ssh.remote_hosts.spawn("test-spawn", || Done::Spawned {
        target: None,
        parent: AgentKey::Pane(1),
        started: Err(RemoteError::Other("sh: codex: not found".into()).into()),
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while h.app.ssh.agent_prompt.is_none() {
        assert!(std::time::Instant::now() < deadline, "the alert never came");
        h.frames(1);
    }
    let Some(AgentPrompt::Failed(title, why)) = &h.app.ssh.agent_prompt else { panic!("{:?}", h.app.ssh.agent_prompt) };
    assert!(title.contains("sub-agent") && why.contains("codex: not found"), "{title}: {why}");
    assert_eq!(h.app.tabs.len(), tabs);
}
