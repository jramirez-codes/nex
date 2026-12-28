//! Recognising agents, reading their status, and done until looked at.

use super::*;

#[test]
fn recognizes_agents() {
    assert_eq!(AgentKind::detect("claude", &v(&["claude"])), Some(AgentKind::CLAUDE));
    assert_eq!(AgentKind::detect("node", &v(&["node", "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"])), Some(AgentKind::CLAUDE));
    assert_eq!(AgentKind::detect("codex", &v(&["codex", "--full-auto"])), Some(AgentKind::CODEX));
    assert_eq!(AgentKind::detect("node", &v(&["node", "/home/u/.npm/bin/codex"])), Some(AgentKind::CODEX));
    let opencode = Some(AgentKind::Cli(nex_host::clis::OPENCODE));
    assert_eq!(AgentKind::detect("opencode", &v(&["/snap/opencode/7/bin/opencode"])), opencode);
    assert_eq!(AgentKind::detect("node", &v(&["node", "/usr/bin/opencode"])), opencode);
    assert_eq!(AgentKind::from_name("opencode"), opencode);
    assert_eq!(AgentKind::detect("node", &v(&["node", "server.js"])), None);
    assert_eq!(AgentKind::detect("fish", &[]), None);
    assert_eq!(AgentKind::detect("codex-helper", &v(&["codex-helper"])), None);
}

#[test]
fn reads_claude_codes_own_word() {
    assert_eq!(nex_host::proto::Status::from_claude("idle").and_then(Status::from_host), Some(Status::Idle));
    assert_eq!(nex_host::proto::Status::from_claude("busy").and_then(Status::from_host), Some(Status::Working));
    assert_eq!(nex_host::proto::Status::from_claude("waiting_for_permission").and_then(Status::from_host), Some(Status::NeedsYou));
    assert_eq!(nex_host::proto::Status::from_claude("Awaiting input").and_then(Status::from_host), Some(Status::NeedsYou));
    assert_eq!(nex_host::proto::Status::from_claude("something-new").and_then(Status::from_host), None);
}

#[test]
fn status_falls_back_through_bell_title_and_output() {
    let now = Instant::now();
    let mut p = probe(1, 0, AgentKind::CLAUDE, now);
    // Claude Code's session file wins over its title.
    p.session_status = Some("busy".into());
    p.mark = Some("✳".into());
    assert_eq!(p.status(now), Status::Working);
    // An unseen bell means it wants you, unless the file says so already anyway.
    p.attention = true;
    assert_eq!(p.status(now), Status::NeedsYou);
    p.attention = false;
    // No file: the title's ✳ is idle, a spinner frame is working.
    p.session_status = None;
    assert_eq!(p.status(now), Status::Idle);
    p.mark = Some("⠂".into());
    assert_eq!(p.status(now), Status::Working);
    // An unknown word in the file falls through to the title too.
    p.session_status = Some("pondering-the-orb".into());
    assert_eq!(p.status(now), Status::Working);

    // Codex has no session file or idle glyph: output on its own means working, but the
    // echo of the user typing doesn't.
    let mut c = probe(2, 0, AgentKind::CODEX, now);
    assert_eq!(c.status(now), Status::Idle);
    c.last_output = now - Duration::from_millis(200);
    assert_eq!(c.status(now), Status::Working);
    c.last_input = now - Duration::from_millis(300);
    assert_eq!(c.status(now), Status::Idle);
}

#[test]
fn status_follows_the_busy_window_edges() {
    let now = Instant::now();
    let ms = Duration::from_millis;
    let mut p = probe(1, 0, AgentKind::CLAUDE, now);
    p.last_output = now - ms(1499);
    assert_eq!(p.status(now), Status::Working);
    p.last_output = now - ms(1500);
    assert_eq!(p.status(now), Status::Idle);
    p.last_output = now - ms(100);
    p.last_input = now - ms(100);
    assert_eq!(p.status(now), Status::Idle);
    // Output stamped after `now` (clock skew) is recent.
    p.last_output = now + Duration::from_secs(1);
    p.last_input = now - Duration::from_secs(60);
    assert_eq!(p.status(now), Status::Working);
    p.session_status = Some("waiting for permission".into());
    assert_eq!(p.status(now), Status::NeedsYou);
    p.session_status = Some("running".into());
    p.attention = true;
    assert_eq!(p.status(now), Status::NeedsYou);
}

#[test]
fn what_nex_host_reports_is_the_status_and_exited_agents_are_not_listed() {
    let at = Instant::now();
    let mut needs = remote("devbox", "a", Status::Working, at);
    needs.attention = true;
    assert_eq!(needs.status(at), Status::NeedsYou, "the pane showing it heard the bell");
    assert_eq!(remote("devbox", "b", Status::Idle, at).status(at), Status::Idle);

    use nex_host::proto::Status as Host;
    assert_eq!(Status::from_host(Host::Working), Some(Status::Working));
    assert_eq!(Status::from_host(Host::Exited), None);
    assert_eq!(Status::from_host(Host::Sleeping), Some(Status::Idle), "asleep is idle, drawn dimmed");
}

#[test]
fn an_agent_that_stops_working_unseen_is_done_until_its_pane_is_looked_at() {
    let at = Instant::now();
    let mut t = Tracker::default();
    // Idle from the start: nothing was finished.
    t.update(vec![claude(1, "idle", at)], at);
    assert_eq!(status_of(&t, key(1)), Status::Idle);
    assert!(!t.wants_you(1));

    t.update(vec![claude(1, "busy", at)], at);
    t.update(vec![claude(1, "idle", at)], at);
    assert_eq!(status_of(&t, key(1)), Status::Done);
    assert!(t.wants_you(1), "its tab gets the dot");
    assert!(t.take_alerted() && !t.take_alerted(), "the window is flagged once");
    // Still done on the next poll, and the dot doesn't flag the window again.
    t.update(vec![claude(1, "idle", at)], at);
    assert_eq!(status_of(&t, key(1)), Status::Done);
    assert!(!t.take_alerted());

    // Looking at another pane changes nothing; looking at its pane makes it idle.
    t.mark_seen(Some(2), at);
    assert_eq!(status_of(&t, key(1)), Status::Done);
    let later = at + Duration::from_secs(5);
    t.mark_seen(Some(1), later);
    assert_eq!(status_of(&t, key(1)), Status::Idle);
    assert_eq!(t.agents()[0].since, later);
    assert!(!t.wants_you(1));
    t.mark_seen(None, later);
    t.update(vec![claude(1, "idle", at)], later);
    assert_eq!(status_of(&t, key(1)), Status::Idle, "and stays idle");
    // Being looked at moved when it's been idle since, not when it finished.
    assert_eq!(t.agents()[0].finished, at, "it finished when it went done");

    // Working again, then done again: it finished anew.
    let again = later + Duration::from_secs(5);
    t.update(vec![claude(1, "busy", at)], later);
    assert_eq!(status_of(&t, key(1)), Status::Working);
    t.update(vec![claude(1, "idle", at)], again);
    assert_eq!(status_of(&t, key(1)), Status::Done);
    assert_eq!(t.agents()[0].finished, again);
}

#[test]
fn an_agent_that_finishes_while_watched_goes_straight_to_idle() {
    let at = Instant::now();
    let mut t = Tracker::default();
    t.update(vec![claude(1, "busy", at)], at);
    t.mark_seen(Some(1), at);
    t.update(vec![claude(1, "idle", at)], at);
    assert_eq!(status_of(&t, key(1)), Status::Idle);
    assert!(!t.wants_you(1) && !t.take_alerted());
}

#[test]
fn an_agent_over_ssh_lights_the_tab_of_the_pane_showing_it() {
    let at = Instant::now();
    let shown = |status| {
        let mut p = remote("devbox", "a", status, at);
        if let Source::Remote { pane, .. } = &mut p.source {
            *pane = Some(7);
        }
        p
    };
    let key = remote_key("devbox", "a");
    let mut t = Tracker::default();
    t.update(vec![shown(Status::Working)], at);
    assert!(!t.wants_you(7));
    // nex-host says it wants input; no bell reached the pane.
    t.update(vec![shown(Status::NeedsYou)], at);
    assert!(t.wants_you(7));
    assert_eq!(key.pane(), None, "the dot goes on the pane, not the card's key");
    t.mark_seen(Some(7), at);
    assert!(!t.wants_you(7));
    t.mark_seen(None, at);
    assert_eq!(status_of(&t, key), Status::NeedsYou, "it still needs you; only the dot is answered");

    // Done while nobody looks, then the pane showing it is looked at.
    t.update(vec![shown(Status::Working)], at);
    t.update(vec![shown(Status::Idle)], at);
    assert_eq!(status_of(&t, key), Status::Done);
    assert!(t.wants_you(7));
    t.mark_seen(Some(7), at);
    assert_eq!(status_of(&t, key), Status::Idle);

    // An agent no pane shows lights no tab, but stays done until it's opened.
    let mut t = Tracker::default();
    t.update(vec![remote("devbox", "b", Status::Working, at)], at);
    t.update(vec![remote("devbox", "b", Status::Idle, at)], at);
    assert_eq!(status_of(&t, remote_key("devbox", "b")), Status::Done);
}

#[test]
fn a_pipelines_status_is_its_cards_working_while_a_stage_works() {
    let now = Instant::now();
    let pipe = |status| Probe { kind: AgentKind::Pipeline, ..remote("box", "p", status, now) };
    let stage = |id: &str, status| {
        let mut s = remote("box", id, status, now);
        s.team.parent = Some(remote_key("box", "p"));
        s
    };
    let key = remote_key("box", "p");
    let mut t = Tracker::default();
    // Its runner printing isn't it running; a stage working is.
    t.update(vec![pipe(Status::Working), stage("a", Status::Idle)], now);
    assert_eq!(t.pipeline_status(key), Some(Status::Idle));
    t.update(vec![pipe(Status::Idle), stage("a", Status::Working)], now);
    assert_eq!(t.pipeline_status(key), Some(Status::Working));
    // Without stages yet, its own.
    t.update(vec![pipe(Status::Working)], now);
    assert_eq!(t.pipeline_status(key), Some(Status::Working));
    // A stage finished unseen while another works: still working, as its badge says.
    t.update(vec![pipe(Status::Idle), stage("a", Status::Done), stage("b", Status::Working)], now);
    assert_eq!(t.pipeline_status(key), Some(Status::Working));
    // Not a pipeline: none.
    assert_eq!(t.pipeline_status(remote_key("box", "a")), None);

    // One an agent started goes by its own run too, not by the agent's team.
    let mut runner = remote("box", "r", Status::NeedsYou, now);
    runner.team.parent = None;
    let mut started = pipe(Status::Idle);
    started.team.parent = Some(remote_key("box", "r"));
    t.update(vec![runner, started, stage("a", Status::Working)], now);
    assert_eq!(t.pipeline_status(key), Some(Status::Working));
}
