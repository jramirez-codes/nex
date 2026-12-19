//! What counts as an agent, how its status is read, and how the list is ordered.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};

use super::model::{AgentKey, AgentKind, Counts, Probe, Source, Status, Team, Tracker, elapsed, remote_key, sub_key};
use super::{AgentsPane, Target};

fn v(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| s.to_string()).collect()
}

fn key(n: u64) -> AgentKey {
    AgentKey::Pane(n)
}

fn probe(pane: u64, tab: usize, kind: AgentKind, at: Instant) -> Probe {
    Probe {
        pane: key(pane),
        tab: Some(tab),
        kind,
        title: String::new(),
        mark: None,
        cwd: Some(PathBuf::from("/home/u/code/nex")),
        session_name: None,
        session_status: None,
        attention: false,
        last_output: at - Duration::from_secs(60),
        last_input: at - Duration::from_secs(60),
        source: Source::Local,
        reported: None,
        team: Team::default(),
    }
}

#[test]
fn recognizes_agents() {
    assert_eq!(AgentKind::detect("claude", &v(&["claude"])), Some(AgentKind::CLAUDE));
    assert_eq!(AgentKind::detect("node", &v(&["node", "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"])), Some(AgentKind::CLAUDE));
    assert_eq!(AgentKind::detect("codex", &v(&["codex", "--full-auto"])), Some(AgentKind::CODEX));
    assert_eq!(AgentKind::detect("node", &v(&["node", "/home/u/.npm/bin/codex"])), Some(AgentKind::CODEX));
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
fn names_by_task_then_session_then_folder() {
    let now = Instant::now();
    let mut p = probe(1, 0, AgentKind::CLAUDE, now);
    p.session_status = Some("idle".into());
    let mut t = Tracker::default();
    let name = |t: &mut Tracker, p: &Probe| {
        t.update(vec![p.clone()], now);
        t.agents()[0].name.clone()
    };
    assert_eq!(name(&mut t, &p), "nex");
    p.session_name = Some("nex-2e".into());
    assert_eq!(name(&mut t, &p), "nex-2e");
    p.title = "Claude Code".into();
    assert_eq!(name(&mut t, &p), "nex-2e", "the generic title isn't a task");
    p.title = "Fix the login redirect".into();
    assert_eq!(name(&mut t, &p), "Fix the login redirect");
}

#[test]
fn the_live_title_is_kept_as_the_task_beside_the_name() {
    let now = Instant::now();
    let mut p = probe(1, 0, AgentKind::CLAUDE, now);
    p.session_name = Some("build-2".into());
    let mut t = Tracker::default();
    let mut seen = |p: &Probe| {
        t.update(vec![p.clone()], now);
        let a = &t.agents()[0];
        (a.name.clone(), a.task.clone(), a.session.clone())
    };
    assert_eq!(seen(&p), ("build-2".into(), None, Some("build-2".into())), "no title: no task yet");
    p.title = "claude".into();
    assert_eq!(seen(&p).1, None, "the program's own name isn't a task");
    p.title = "Fix the login redirect".into();
    assert_eq!(seen(&p), ("Fix the login redirect".into(), Some("Fix the login redirect".into()), Some("build-2".into())));
    p.title = "Write its tests".into();
    assert_eq!(seen(&p).1.as_deref(), Some("Write its tests"), "it follows the title");

    // A pipeline's title is how its run stands: its card keeps its name.
    p.kind = AgentKind::Pipeline;
    p.session_name = Some("feature".into());
    p.title = "2 building · 1 merged — ✓ build approved".into();
    assert_eq!(seen(&p), ("feature".into(), Some("2 building · 1 merged — ✓ build approved".into()), Some("feature".into())));
}

#[test]
fn sorts_by_need_then_tab_and_keeps_time_in_state() {
    let start = Instant::now();
    let mut idle = probe(5, 0, AgentKind::CLAUDE, start);
    idle.session_status = Some("idle".into());
    let mut working = probe(3, 1, AgentKind::CLAUDE, start);
    working.session_status = Some("busy".into());
    let mut waiting = probe(9, 2, AgentKind::CODEX, start);
    waiting.attention = true;
    let mut also_idle = probe(2, 0, AgentKind::CLAUDE, start);
    also_idle.session_status = Some("idle".into());

    let mut t = Tracker::default();
    t.update(vec![idle.clone(), working.clone(), waiting.clone(), also_idle.clone()], start);
    let order: Vec<AgentKey> = t.agents().iter().map(|a| a.pane).collect();
    assert_eq!(order, [9, 3, 2, 5].map(key));
    assert_eq!(t.counts(), Counts { needs_you: 1, done: 0, working: 1, idle: 2 });
    assert_eq!(t.counts().summary(), "1 needs you · 1 working · 2 idle");

    // Still idle a minute later: its clock keeps running. Working → idle restarts it.
    let later = start + Duration::from_secs(60);
    working.session_status = Some("idle".into());
    t.update(vec![idle, working, also_idle], later);
    let since = |pane| t.agents().iter().find(|a| a.pane == key(pane)).unwrap().since;
    assert_eq!(since(5), start);
    assert_eq!(since(3), later);
    assert_eq!(t.counts().summary(), "1 done · 2 idle", "it stopped working while nobody looked");
}

#[test]
fn summaries_and_elapsed_times() {
    assert_eq!(Counts::default().summary(), "No agents running");
    assert_eq!(Counts { needs_you: 2, working: 1, ..Counts::default() }.summary(), "2 need you · 1 working");
    assert_eq!(Counts { working: 3, idle: 1, ..Counts::default() }.headline(), "3 working");
    assert_eq!(Counts { done: 1, working: 3, ..Counts::default() }.headline(), "1 done");
    assert_eq!(Counts::default().headline(), "None running");
    assert_eq!(elapsed(Duration::from_secs(2)), "now");
    assert_eq!(elapsed(Duration::from_secs(42)), "42s");
    assert_eq!(elapsed(Duration::from_secs(600)), "10m");
    assert_eq!(elapsed(Duration::from_secs(7300)), "2h");
    assert_eq!(elapsed(Duration::from_secs(200_000)), "2d");
}

fn at(x: f32, y: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
}

/// A row's stop, one 66 high at `n`th place from the top.
fn row_at(k: AgentKey, n: usize) -> (Target, egui::Rect) {
    (Target::Row(k), at(10.0, 66.0 * n as f32, 600.0, 66.0))
}

/// The stop of the link under the `n`th row to pipeline `p`.
fn link_at(k: AgentKey, p: AgentKey, n: usize) -> (Target, egui::Rect) {
    (Target::Link { row: k, pipeline: p }, at(10.0, 66.0 * n as f32, 600.0, 66.0))
}

#[test]
fn keys_move_through_rows_in_reading_order_and_jump() {
    let mut a = AgentsPane::new();
    a.targets = (10..15).enumerate().map(|(n, k)| row_at(key(k), n)).collect();
    a.selected = Some(key(10));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(11)));
    assert!(a.key(Key::J, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(12)));
    assert!(a.key(Key::ArrowRight, Modifiers::NONE) && a.key(Key::L, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(14)));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(14)), "nothing after the last");
    assert!(a.key(Key::ArrowUp, Modifiers::NONE) && a.key(Key::K, Modifiers::NONE) && a.key(Key::ArrowLeft, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(11)));
    assert!(a.key(Key::H, Modifiers::NONE));
    assert!(a.key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(10)), "nothing before the first");
    assert!(a.key(Key::End, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(14)));
    assert!(a.key(Key::Home, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(10)));
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!(a.requests, vec![super::Request::Focus(key(10))]);
    assert!(a.view.jumped, "jumping puts the highlight away until a key moves it");
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert!(!a.view.jumped && a.view.reveal_selection, "moving shows it, and scrolls to it");
    // Shortcuts with modifiers aren't the pane's.
    assert!(!a.key(Key::J, Modifiers::CTRL));
    assert!(!a.key(Key::Q, Modifiers::NONE));
}

#[test]
fn a_rows_links_are_stops_right_after_it() {
    let mut a = AgentsPane::new();
    let (lead, p1, p2, other) = (key(1), key(5), key(6), key(9));
    a.targets = vec![row_at(p1, 0), row_at(p2, 1), row_at(lead, 2), link_at(lead, p1, 2), link_at(lead, p2, 2), row_at(other, 3)];
    a.selected = Some(lead);
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!((a.selected, a.link), (Some(lead), Some(p1)));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!((a.selected, a.link), (Some(lead), Some(p2)));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!((a.selected, a.link), (Some(other), None));
    assert!(a.key(Key::ArrowUp, Modifiers::NONE) && a.key(Key::ArrowUp, Modifiers::NONE));
    assert_eq!((a.selected, a.link), (Some(lead), Some(p1)));
    // Enter on a link follows it: the pipeline's row is selected and flashed.
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!((a.selected, a.link), (Some(p1), None));
    assert_eq!(a.view.follow, Some(p1));
    assert!(a.requests.is_empty(), "following a link jumps nowhere");
    assert!(a.view.reveal_selection && !a.view.jumped);
    // Space does too; Delete on a link stops nothing.
    (a.selected, a.link) = (Some(lead), Some(p2));
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert_eq!((a.selected, a.link), (Some(p2), None));
    (a.selected, a.link) = (Some(lead), Some(p2));
    assert!(a.key(Key::Delete, Modifiers::NONE));
    assert!(a.requests.is_empty());
    // Delete on a row asks to stop it.
    (a.selected, a.link) = (Some(lead), None);
    assert!(a.key(Key::Delete, Modifiers::NONE));
    assert_eq!(a.requests, vec![super::Request::Dismiss(lead)]);
}

#[test]
fn space_opens_and_closes_a_team_and_keys_go_through_its_members() {
    let mut a = AgentsPane::new();
    // A team (lead 1, members 2 and 3) with a row under it.
    a.team_of = std::collections::HashMap::from([(key(1), key(1)), (key(2), key(1)), (key(3), key(1))]);
    a.targets = vec![row_at(key(1), 0), row_at(key(9), 1)];
    a.selected = Some(key(1));
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert!(a.expanded.contains(&key(1)), "open");
    assert!(a.requests.is_empty(), "Space on a team opens it rather than jumping");
    // Drawn open: its rows are stops after it.
    a.targets = vec![row_at(key(1), 0), row_at(key(2), 1), row_at(key(3), 2), row_at(key(9), 3)];
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(2)));
    assert!(a.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(a.selected, Some(key(3)));
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!(a.requests, vec![super::Request::Focus(key(3))], "Enter jumps to the member");
    // Closing it from a member takes the highlight back up to the team's top row.
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert!(a.expanded.is_empty());
    assert_eq!(a.selected, Some(key(1)));
    // Space on a row that isn't a team jumps to it.
    a.selected = Some(key(9));
    a.requests.clear();
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert_eq!(a.requests, vec![super::Request::Focus(key(9))]);
}

#[test]
fn space_on_a_sub_agents_row_opens_its_tab_rather_than_closing_its_team() {
    let mut a = AgentsPane::new();
    // An open team: an agent (1), a helper (2), and a sub-agent it runs.
    let s = sub_key(key(1), "a1b2");
    a.team_of = std::collections::HashMap::from([(key(1), key(1)), (key(2), key(1)), (s, key(1))]);
    a.expanded.insert(key(1));
    a.targets = vec![row_at(key(1), 0), row_at(key(2), 1), row_at(s, 2)];
    a.selected = Some(s);
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert_eq!(a.requests, vec![super::Request::Focus(s)], "the app opens (or focuses) its tab");
    assert!(a.expanded.contains(&key(1)), "still open");
    assert!(a.key(Key::Enter, Modifiers::NONE));
    assert_eq!(a.requests, vec![super::Request::Focus(s), super::Request::Focus(s)]);
    // Space on another member still closes the team.
    a.selected = Some(key(2));
    assert!(a.key(Key::Space, Modifiers::NONE));
    assert!(a.expanded.is_empty());
}

fn remote(host: &str, session: &str, status: Status, at: Instant) -> Probe {
    let target = crate::remote::SshTarget { opts: vec![], destination: host.into() };
    Probe {
        pane: remote_key(host, session),
        tab: None,
        reported: Some(status),
        source: Source::Remote { host: host.into(), target, session: session.into(), pane: None, asleep: false },
        ..probe(0, 0, AgentKind::CLAUDE, at)
    }
}

#[test]
fn agents_on_ssh_hosts_have_keys_no_pane_has() {
    let k = remote_key("devbox", "3fa91c0e");
    assert_eq!(k, remote_key("devbox", "3fa91c0e"), "the same card every poll");
    assert_ne!(k, remote_key("gpu", "3fa91c0e"));
    assert_eq!(k.pane(), None);
}

#[test]
fn agent_keys_are_never_panes() {
    assert_eq!(remote_key("h", "s").pane(), None);
    assert_eq!(sub_key(AgentKey::Pane(3), "a").pane(), None);
    assert_eq!(AgentKey::Pane(3).pane(), Some(3));
}

#[test]
fn agent_keys_are_stable_and_distinct() {
    let (remote, sub) = (remote_key("h", "s"), sub_key(key(3), "a"));
    assert_eq!(remote, remote_key("h", "s"));
    assert_eq!(sub, sub_key(key(3), "a"));
    assert_ne!(remote, remote_key("other", "s"));
    assert_ne!(remote, remote_key("h", "other"));
    assert_ne!(sub, sub_key(key(4), "a"));
    assert_ne!(sub, sub_key(key(3), "b"));
    assert_ne!(remote, sub);
}

#[test]
fn agent_keys_sort_panes_then_subs_then_remote() {
    let (sub, remote) = (sub_key(key(1), "a"), remote_key("h", "s"));
    assert!(AgentKey::Pane(u64::MAX) < sub);
    assert!(sub < remote);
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

fn claude(pane: u64, status: &str, at: Instant) -> Probe {
    Probe { session_status: Some(status.into()), ..probe(pane, 0, AgentKind::CLAUDE, at) }
}

fn status_of(t: &Tracker, pane: AgentKey) -> Status {
    t.agents().iter().find(|a| a.pane == pane).unwrap().status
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
fn sorts_done_between_needs_you_and_working() {
    let at = Instant::now();
    let mut t = Tracker::default();
    t.update(vec![claude(1, "busy", at), claude(2, "busy", at), claude(3, "busy", at)], at);
    t.update(vec![claude(1, "busy", at), claude(2, "idle", at), claude(3, "waiting_for_permission", at)], at);
    let order: Vec<(AgentKey, Status)> = t.agents().iter().map(|a| (a.pane, a.status)).collect();
    assert_eq!(order, vec![(key(3), Status::NeedsYou), (key(2), Status::Done), (key(1), Status::Working)]);
    assert_eq!(t.counts().summary(), "1 needs you · 1 done · 1 working");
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
fn sub_agents_are_not_counted_and_never_ask_for_you() {
    let now = Instant::now();
    let lead = probe(1, 0, AgentKind::CLAUDE, now);
    let sub = |id: &str, status| Probe {
        pane: sub_key(key(1), id),
        title: format!("task {id}"),
        source: Source::Sub { lead: key(1), id: "x".into(), pane: Some(1) },
        reported: Some(status),
        team: Team { parent: Some(key(1)), role: Some("Explore".into()), started: 0, sub: true },
        ..lead.clone()
    };
    let mut t = Tracker::default();
    t.update(vec![lead.clone(), sub("a", Status::Working)], now);
    assert_eq!(t.counts().total(), 1, "the agent, not its sub-agent");
    t.update(vec![lead.clone(), sub("a", Status::Done)], now + Duration::from_secs(5));
    assert!(!t.take_alerted() && !t.wants_you(1), "its agent's pane says when it wants you");
    assert_eq!(t.agents().iter().find(|a| a.team.sub).map(|a| a.status), Some(Status::Done));

    let k = sub_key(remote_key("h", "s"), "a");
    assert!(matches!(k, AgentKey::Sub(_)) && matches!(remote_key("h", "s"), AgentKey::Remote(_)));
    assert_eq!(k, sub_key(remote_key("h", "s"), "a"));
    assert_ne!(k, sub_key(remote_key("h", "s"), "b"));
}

#[test]
fn the_list_is_the_same_one_until_an_agent_changes() {
    let now = Instant::now();
    let probes = |output: Instant| {
        let mut busy = probe(2, 1, AgentKind::CODEX, now);
        busy.last_output = output;
        vec![probe(1, 0, AgentKind::CODEX, now), busy]
    };
    let mut t = Tracker::default();
    t.update(probes(now), now);
    let first = t.agents().generation();
    let shared = t.agents()[0].clone();

    // Polls that find every agent as it was keep the list, and the agents in it.
    t.update(probes(now), now + Duration::from_millis(100));
    t.mark_seen(None, now);
    t.mark_seen(Some(1), now);
    assert_eq!(t.agents().generation(), first);
    assert!(std::sync::Arc::ptr_eq(&shared, &t.agents()[0]));

    // One stops working, unseen: a new list.
    let later = now + Duration::from_secs(60);
    t.update(probes(now), later);
    let second = t.agents().generation();
    assert_ne!(second, first);
    assert_eq!(status_of(&t, key(2)), Status::Done);
    // Looking at it changes it again (done to idle); looking twice doesn't.
    t.mark_seen(Some(2), later);
    let third = t.agents().generation();
    assert!(third != second && third != first);
    t.mark_seen(Some(2), later);
    assert_eq!(t.agents().generation(), third);
}

#[test]
fn the_counts_are_worded_when_they_change_not_when_they_are_read() {
    let now = Instant::now();
    let mut t = Tracker::default();
    assert_eq!((t.summary(), t.headline()), ("No agents running", "None running"));

    let probes = |title: &str, output: Instant| {
        let mut busy = probe(2, 1, AgentKind::CODEX, now);
        busy.last_output = output;
        busy.title = title.into();
        vec![probe(1, 0, AgentKind::CODEX, now), busy]
    };
    t.update(probes("one task", now), now);
    assert_eq!((t.summary(), t.headline()), ("1 working · 1 idle", "1 working"));
    assert_eq!((t.summary(), t.headline()), (t.counts().summary().as_str(), t.counts().headline().as_str()));
    let (summary, headline) = (t.summary().as_ptr(), t.headline().as_ptr());

    // The list changes but the counts don't: the same text, not written again.
    t.update(probes("another task", now), now);
    assert_eq!((t.summary().as_ptr(), t.headline().as_ptr()), (summary, headline));

    // The counts change, with a poll or by looking at a pane: so does the text.
    let later = now + Duration::from_secs(60);
    t.update(probes("another task", now), later);
    assert_eq!((t.summary(), t.headline()), ("1 done · 1 idle", "1 done"));
    t.mark_seen(Some(2), later);
    assert_eq!((t.summary(), t.headline()), ("2 idle", "2 idle"));
    assert_eq!(t.counts(), Counts { idle: 2, ..Counts::default() });
}

#[test]
fn viewing_marks_the_agents_in_the_tabs_panes_the_focused_one_first() {
    use super::model::{Seen, Viewing};
    let now = Instant::now();
    let mut t = Tracker::default();
    let mut detached = remote("devbox", "a", Status::Working, now);
    let mut attached = remote("devbox", "b", Status::Working, now);
    if let Source::Remote { pane, .. } = &mut attached.source {
        *pane = Some(5);
    }
    let mut sub = Probe { pane: sub_key(key(1), "x"), ..probe(0, 0, AgentKind::CLAUDE, now) };
    // Its tab is pane 9.
    sub.source = Source::Sub { lead: key(1), id: "x".into(), pane: Some(9) };
    sub.team = Team { parent: Some(key(1)), role: None, started: 0, sub: true };
    if let Source::Remote { pane, .. } = &mut detached.source {
        *pane = None;
    }
    t.update(
        vec![probe(1, 0, AgentKind::CLAUDE, now), probe(2, 0, AgentKind::CODEX, now), probe(3, 1, AgentKind::CLAUDE, now), detached, attached, sub],
        now,
    );
    let seen = |v: &Viewing, card: AgentKey| v.of(t.agents().iter().find(|a| a.pane == card).unwrap());

    // A split of two: the focused one is the primary, its neighbour shares the tab.
    let split = Viewing { panes: vec![1, 2, 5], primary: Some(2), pinned: vec![] };
    assert_eq!(seen(&split, key(2)), Some(Seen::Primary));
    assert_eq!(seen(&split, key(1)), Some(Seen::Shared));
    assert_eq!(seen(&split, key(3)), None, "on another tab");
    assert_eq!(seen(&split, remote_key("devbox", "b")), Some(Seen::Shared), "an ssh agent by the pane attached to it");
    assert_eq!(seen(&split, remote_key("devbox", "a")), None, "a detached one never is");
    assert_eq!(seen(&split, sub_key(key(1), "x")), None, "a sub-agent by its own tab, not its agent's pane");
    assert_eq!(seen(&Viewing { panes: vec![9], primary: Some(9), pinned: vec![] }, sub_key(key(1), "x")), Some(Seen::Primary));
    // Zoomed: only the focused pane.
    let zoomed = Viewing { panes: vec![1], primary: Some(1), pinned: vec![] };
    assert_eq!(seen(&zoomed, key(1)), Some(Seen::Primary));
    assert_eq!(seen(&zoomed, key(2)), None);
    assert_eq!(seen(&Viewing::default(), key(1)), None);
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
