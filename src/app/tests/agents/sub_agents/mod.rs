//! Sub-agents in the Agents pane: each opens in a tab of its own, which a second click
//! focuses, and closing that tab closes only the view.

mod delete_and_spawn;

use std::time::{Duration, Instant};

use egui::Vec2;

use crate::agents::model::{AgentKey, AgentKind, Probe, Source, Status, remote_key};
use crate::app::actions::Action;
use crate::app::tests::TestApp;
use crate::app::tests::agents::probe;
use crate::config::Config;

#[test]
fn a_sub_agent_opens_in_a_tab_of_its_own_and_a_second_click_focuses_it() {
    use crate::agents::model::{Team, sub_key};
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let claude = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::NewTab);
    h.frames(1);
    let codex = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::NewTab);
    h.frames(1);
    let stage_pane = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    let id = h.app.tabs.home().unwrap().root.iter().find(|p| h.app.panes.agents(*p).is_some()).unwrap();
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);

    // A sub-agent of `lead` (the card it's under), as the poll makes them: shown in the
    // pane `app` has following it, if any.
    let sub = |app: &crate::app::App, lead: &Probe, sub_id: &str| {
        let key = sub_key(lead.pane, sub_id);
        let pane = app.agents.sub_views.get(&key).copied();
        Probe {
            pane: key,
            tab: pane.and_then(|p| app.tabs.iter().position(|t| t.contains(p))),
            source: Source::Sub { lead: lead.pane, id: sub_id.into(), pane },
            reported: Some(Status::Working),
            team: Team { parent: Some(lead.pane), role: Some("Explore".into()), started: 1, sub: true },
            ..lead.clone()
        }
    };
    let lead_claude = probe(claude, Some(0), AgentKind::CLAUDE, "busy");
    let lead_codex = probe(codex, Some(1), AgentKind::CODEX, "busy");
    // A pipeline stage on an ssh host, attached to in the third tab, running one of its
    // own. Its ssh never gets anywhere (a proxy that just waits): the tab stays open.
    let opts = vec!["-o".to_string(), "ProxyCommand=sleep 5".to_string()];
    let target = crate::remote::SshTarget { opts, destination: "nex-test.invalid".into() };
    let pipe = Probe {
        pane: remote_key("devbox", "pipe"),
        kind: AgentKind::Pipeline,
        source: Source::Remote { host: "devbox".into(), target: target.clone(), session: "pipe".into(), pane: None, asleep: false },
        reported: Some(Status::Working),
        ..probe(0, None, AgentKind::Pipeline, "")
    };
    let stage = Probe {
        pane: remote_key("devbox", "build"),
        tab: Some(2),
        source: Source::Remote { host: "devbox".into(), target, session: "build".into(), pane: Some(stage_pane), asleep: false },
        reported: Some(Status::Working),
        team: Team { parent: Some(pipe.pane), role: Some("build".into()), started: 1, sub: false },
        ..probe(0, Some(2), AgentKind::CLAUDE, "")
    };
    let pipe_key = pipe.pane;
    let leads =
        [(lead_claude.clone(), "c1", AgentKey::Pane(claude)), (lead_codex.clone(), "x1", AgentKey::Pane(codex)), (stage.clone(), "s1", pipe_key)];
    let poll = |app: &mut crate::app::App| {
        let mut agents = vec![lead_claude.clone(), lead_codex.clone(), pipe.clone(), stage.clone()];
        agents.extend(leads.iter().map(|(lead, s, _)| sub(app, lead, s)));
        app.agents.tracker.update(agents, Instant::now());
    };
    poll(&mut h.app);
    h.frames(1);

    let key = |app: &mut crate::app::App, k| app.panes.agents_mut(id).unwrap().key(k, egui::Modifiers::NONE);
    let to_agents = |h: &mut TestApp| {
        if !h.app.tabs.home_shown() {
            h.app.pending.push(Action::ToggleAgentsTab);
            h.frames(1);
        }
        assert!(h.app.tabs.home_shown());
    };
    for (n, (lead, sub_id, card)) in leads.iter().enumerate() {
        let sub_card = sub_key(lead.pane, sub_id);
        to_agents(&mut h);
        // Space opens its card, the arrows go down its rows to it, then Enter (the first
        // time) or Space (the second).
        h.app.panes.agents_mut(id).unwrap().selected = Some(*card);
        key(&mut h.app, egui::Key::Space);
        h.frames(1);
        for _ in 0..3 {
            if h.app.panes.agents(id).unwrap().selected != Some(sub_card) {
                key(&mut h.app, egui::Key::ArrowDown);
            }
        }
        assert_eq!(h.app.panes.agents(id).unwrap().selected, Some(sub_card));
        let tabs = h.app.tabs.len();
        key(&mut h.app, egui::Key::Enter);
        h.frames(1);
        h.frames(1);
        assert_eq!(h.app.tabs.len(), tabs + 1, "sub-agent {n} opened a tab of its own");
        assert!(!h.app.tabs.home_shown());
        let view = h.app.focused_pane().unwrap();
        assert!(![claude, codex, stage_pane].contains(&view), "not its agent's pane");
        assert_eq!(h.app.agents.sub_views.get(&sub_card), Some(&view));
        poll(&mut h.app);
        let shown = h.app.agents.tracker.agents().iter().find(|a| a.pane == sub_card).unwrap().shown_pane();
        assert_eq!(shown, Some(view), "its card's pane is the tab following it");

        // Again, from another tab: that tab is focused, none opened.
        h.app.show_tab(0);
        to_agents(&mut h);
        h.app.panes.agents_mut(id).unwrap().selected = Some(sub_card);
        key(&mut h.app, egui::Key::Space);
        h.frames(1);
        h.frames(1);
        assert_eq!((h.app.tabs.len(), h.app.focused_pane()), (tabs + 1, Some(view)), "sub-agent {n}'s tab, focused");
    }

    // Its agent's pane on screen beside the Agents pane makes no difference.
    h.app.show_tab(0);
    h.frames(1);
    h.app.split_agents(&h.ctx, claude, crate::pane::Axis::Horizontal);
    h.frames(1);
    let side = h.app.tabs[0].root.iter().find(|p| h.app.panes.agents(*p).is_some()).unwrap();
    // (Tracking for real finds no agents in these shells: the poll stands in for it.)
    poll(&mut h.app);
    h.frames(1);
    let c1 = sub_key(AgentKey::Pane(claude), "c1");
    let tabs = h.app.tabs.len();
    h.app.panes.agents_mut(side).unwrap().selected = Some(AgentKey::Pane(claude));
    h.app.panes.agents_mut(side).unwrap().key(egui::Key::Space, egui::Modifiers::NONE);
    h.frames(1);
    h.app.panes.agents_mut(side).unwrap().selected = Some(c1);
    h.app.panes.agents_mut(side).unwrap().key(egui::Key::Enter, egui::Modifiers::NONE);
    h.frames(1);
    h.frames(1);
    assert_eq!(h.app.tabs.len(), tabs);
    assert_eq!(h.app.focused_pane(), h.app.agents.sub_views.get(&c1).copied(), "its tab, not the agent's pane already on screen");

    // Closing the tab closes only the view: the next click opens a new one.
    let view = h.app.agents.sub_views[&c1];
    h.app.close_pane(&h.ctx, view);
    h.frames(1);
    h.app.track_agents();
    assert!(!h.app.agents.sub_views.contains_key(&c1));
    assert!(h.app.panes.is_terminal(claude), "its agent's pane is untouched");
    poll(&mut h.app);
    let tabs = h.app.tabs.len();
    h.app.focus_agent(&h.ctx, c1);
    h.frames(1);
    assert_eq!(h.app.tabs.len(), tabs + 1);
}
