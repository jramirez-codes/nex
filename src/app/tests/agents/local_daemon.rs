//! This machine's own `nex-host` daemon in the Agents pane. Nothing here connects to a real
//! one: the watch is a fake, and the `nex-host` a pane runs is a stand-in in a temp folder.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Shape, Vec2};

use crate::agents::model::{AgentKey, AgentKind, DAEMON_HOST, Source, remote_key};
use crate::app::actions::Action;
use crate::app::ssh::hosts::AgentPrompt;
use crate::app::tests::{TempDir, TestApp};
use crate::config::Config;
use crate::remote::host::{Snapshot, State};

fn session(id: &str, kind: &str, cwd: &str, stage: Option<(&str, &str)>) -> nex_host::proto::Session {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": kind, "name": format!("name {id}"), "cwd": cwd, "argv": [kind], "pid": 1, "started": 0,
        "last_output": 0, "last_input": 0, "status": "working",
        "parent": stage.map(|(parent, _)| parent), "role": stage.map(|(_, role)| role)
    }))
    .unwrap()
}

fn live(sessions: Vec<nex_host::proto::Session>) -> Snapshot {
    Snapshot { state: State::Live, sessions, updated: Some(Instant::now()), ..Default::default() }
}

/// A `nex-host` that says it attached, as the real one does, and then waits. It has to be a
/// binary by that name for the pane's process to go by it (a `#!` script goes by its shell's
/// on macOS): a link to `bash`, which as `nex-host attach ID` runs the script `attach` in the
/// pane's folder, the session's `dir`.
fn fake_nex_host(dir: &TempDir) -> PathBuf {
    let bin = dir.join("nex-host");
    if !bin.exists() {
        std::os::unix::fs::symlink("/bin/bash", &bin).unwrap();
        // The last `:` keeps bash from handing its process over to `sleep`.
        std::fs::write(dir.join("attach"), "printf '\\033]7700;nex-agent=%s\\007' \"$1\"\nsleep 30\n:\n").unwrap();
    }
    bin
}

fn app(cfg: Config) -> TestApp {
    let mut h = TestApp::new(cfg, Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    h
}

/// Every piece of text the next frame paints.
fn painted(h: &mut TestApp) -> Vec<String> {
    fn texts(shape: &Shape, out: &mut Vec<String>) {
        match shape {
            Shape::Text(t) => out.push(t.galley.text().to_string()),
            Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.frame(vec![]).shapes.iter().for_each(|s| texts(&s.shape, &mut out));
    out
}

fn cards(h: &TestApp, key: AgentKey) -> usize {
    h.app.agents.tracker.agents().iter().filter(|a| a.pane == key).count()
}

#[test]
fn a_pipeline_and_its_stages_are_one_group_from_this_machine() {
    let dir = TempDir::new("daemon-pipeline");
    let cwd = dir.to_string_lossy().into_owned();
    let mut h = app(Config::default());
    let sessions = vec![
        session("aaaa0001", "pipeline", &cwd, None),
        session("aaaa0002", "claude", &cwd, Some(("aaaa0001", "build"))),
        session("aaaa0003", "codex", &cwd, Some(("aaaa0001", "review"))),
        // An agent on its own: its row says where it is (a pipeline's says its age).
        session("aaaa0004", "claude", &cwd, None),
    ];
    let _wake = h.app.ssh.remote_hosts.watch_fake_local(fake_nex_host(&dir), live(sessions));
    h.app.track_agents();

    let pipeline = remote_key(DAEMON_HOST, "aaaa0001");
    let agents = h.app.agents.tracker.agents();
    let lead = agents.iter().find(|a| a.pane == pipeline).expect("the pipeline is listed");
    assert_eq!((lead.kind, lead.team.parent), (AgentKind::Pipeline, None));
    for (id, role) in [("aaaa0002", "build"), ("aaaa0003", "review")] {
        let a = agents.iter().find(|a| a.pane == remote_key(DAEMON_HOST, id)).expect("its stage is listed");
        assert_eq!((a.team.parent, a.team.role.as_deref()), (Some(pipeline), Some(role)));
    }
    for a in agents.iter() {
        assert!(matches!(a.source, Source::Daemon { pane: None, asleep: false, .. }), "{:?}", a.source);
        assert_eq!(a.cwd.as_deref(), Some(dir.path()), "the folder as it is, absolute");
    }
    h.frames(2);
    let texts = painted(&mut h);
    assert!(texts.iter().any(|t| t.contains("Detached")), "{texts:?}");
}

#[test]
fn a_pane_attached_to_a_daemon_agent_is_its_card() {
    let dir = TempDir::new("daemon-attach");
    let mut h = app(Config::default());
    let cwd = dir.to_string_lossy().into_owned();
    let _wake = h.app.ssh.remote_hosts.watch_fake_local(fake_nex_host(&dir), live(vec![session("3fa91c0e", "claude", &cwd, None)]));
    h.app.track_agents();
    let key = remote_key(DAEMON_HOST, "3fa91c0e");
    let tabs = h.app.tabs.len();
    h.pass(|app, ctx| app.focus_agent(ctx, key));
    assert_eq!(h.app.tabs.len(), tabs + 1, "opened a tab on it");

    let shown = |h: &TestApp| h.app.agents.tracker.agents().iter().find(|a| a.pane == key).and_then(|a| a.shown_pane());
    let deadline = Instant::now() + Duration::from_secs(10);
    while shown(&h).is_none() {
        assert!(Instant::now() < deadline, "the card never found its pane");
        std::thread::sleep(Duration::from_millis(10));
        h.frames(1);
        for (_, t) in h.app.panes.terminals_mut() {
            t.refresh_process_info();
        }
        h.app.track_agents();
    }
    let pane = shown(&h).unwrap();
    assert_eq!(h.app.focused_pane(), Some(pane));
    assert_eq!(cards(&h, key), 1);
    assert!(!h.app.agents.tracker.agents().iter().any(|a| a.pane == AgentKey::Pane(pane)), "and no card as a local agent");
    assert!(h.app.is_agent_pane(pane));
    let saved = h.app.panes.terminal(pane).unwrap().running_command(|_, _| None).expect("a restart runs something");
    assert_eq!(saved[1..], ["attach", "3fa91c0e"], "it attaches again, not a plain shell: {saved:?}");

    h.pass(|app, ctx| app.focus_agent(ctx, key));
    assert_eq!(h.app.tabs.len(), tabs + 1, "focused it, without a new tab");
    assert_eq!(h.app.focused_pane(), Some(pane));

    let notice = h.app.detach_notice(pane).expect("it says the agent stays");
    assert!(notice.contains("keeps running") && notice.contains("Claude"), "{notice}");
    h.act(Action::ClosePane(pane));
    let toast = h.app.chrome.toast.as_ref().map(|t| t.text().to_string());
    assert_eq!(toast, Some(notice));
}

#[test]
fn delete_on_a_daemon_agent_asks_before_stopping_it() {
    let dir = TempDir::new("daemon-stop");
    let mut h = app(Config::default());
    let _wake = h.app.ssh.remote_hosts.watch_fake_local(fake_nex_host(&dir), live(vec![session("3fa91c0e", "claude", "", None)]));
    h.app.track_agents();
    let key = remote_key(DAEMON_HOST, "3fa91c0e");
    assert_eq!(h.app.agents.tracker.agents().iter().find(|a| a.pane == key).unwrap().cwd, None, "no folder, none shown");
    h.app.dismiss_agent(key);
    // Never answered: Stop would run `nex-host kill`.
    match &h.app.ssh.agent_prompt {
        Some(AgentPrompt::Stop { target: None, session, .. }) => assert_eq!(session, "3fa91c0e"),
        other => panic!("expected the stop alert for this machine, got {other:?}"),
    }
}

#[test]
fn this_machine_is_watched_when_nex_host_is_installed() {
    let dir = TempDir::new("daemon-watch");
    let watched = |h: &TestApp| h.app.ssh.remote_hosts.with_local_snapshot(|_| ()).is_some();
    let mut h = app(Config::default());
    h.app.ssh.remote_hosts.sync_local(false);
    assert!(!watched(&h), "no nex-host, no watch");

    let bin = fake_nex_host(&dir);
    let _wake = h.app.ssh.remote_hosts.watch_fake_local(bin.clone(), Snapshot::default());
    h.app.ssh.remote_hosts.sync_local(true);
    assert!(!watched(&h), "none in a window on another host");
    h.app.ssh.remote_hosts.sync_local(false);
    assert!(watched(&h), "one once it's installed");

    std::fs::remove_file(bin).unwrap();
    h.app.ssh.remote_hosts.sync_local(false);
    assert!(!watched(&h), "and none once it's gone");
}

#[test]
fn ssh_agents_off_still_lists_this_machines_agents() {
    let dir = TempDir::new("daemon-no-ssh");
    let mut h = app(Config { ssh_agents: false, ..Config::default() });
    let _wake = h.app.ssh.remote_hosts.watch_fake_local(fake_nex_host(&dir), live(vec![session("3fa91c0e", "claude", "/", None)]));
    h.app.track_agents();
    assert_eq!(cards(&h, remote_key(DAEMON_HOST, "3fa91c0e")), 1);
}
