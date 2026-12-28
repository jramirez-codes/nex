//! The list: names, sorting, counts, elapsed times, when it's kept, and what's viewed.

use super::*;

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

    let mut p = probe(1, 0, AgentKind::Cli(nex_host::clis::OPENCODE), now);
    p.title = "OpenCode".into();
    assert_eq!(name(&mut t, &p), "nex");
    p.title = "OC | Fix the login redirect".into();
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
    use crate::agents::model::{Seen, Viewing};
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
