//! Ctrl+Shift+A opens an Agents pane beside the focused pane and closes it again; it draws
//! (empty, and full of agents at every width), jumps to an agent, and comes back with the
//! session. The title bar's label opens the Agents tab, while `--explorer` still gets Files.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::Vec2;

use crate::agents::model::{AgentKey, AgentKind, Probe, Source, Status, remote_key};
use crate::app::actions::Action;
use crate::app::tests::TestApp;
use crate::config::Config;
use crate::session::PaneKind;

fn probe(pane: u64, tab: Option<usize>, kind: AgentKind, status: &str) -> Probe {
    let now = Instant::now();
    Probe {
        pane: AgentKey::Pane(pane),
        tab,
        kind,
        title: "Refactor the session reader".into(),
        mark: Some("✳".into()),
        cwd: Some(PathBuf::from("/home/u/code/nex")),
        session_name: None,
        session_status: Some(status.into()),
        attention: false,
        last_output: now - Duration::from_secs(30),
        last_input: now - Duration::from_secs(30),
        source: Source::Local,
        reported: None,
        team: Default::default(),
    }
}

#[test]
fn ctrl_shift_a_toggles_an_agents_pane_that_draws_jumps_and_restores() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let shell = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::NewTab);
    h.frames(1);
    let other = h.app.focused_pane().unwrap();
    assert_ne!(shell, other);

    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    let id = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    assert_eq!(h.app.focused_pane(), Some(id));
    assert_eq!(h.app.pane_label(id).0, "Agents");
    // Empty, then with agents (pretend both shells run one), wide to narrow.
    for width in [1400.0, 500.0] {
        h.screen.x = width;
        h.frames(1);
    }
    h.screen.x = 1400.0;
    // Hold off the process poll, which would find no agents in these shells.
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let agents = vec![probe(shell, Some(0), AgentKind::CLAUDE, "busy"), probe(other, Some(1), AgentKind::CODEX, "waiting")];
    h.app.agents.tracker.update(agents, Instant::now());
    for width in [1400.0, 900.0, 700.0, 420.0, 260.0] {
        for _ in 0..2 {
            h.screen.x = width;
            h.frames(1);
        }
    }
    h.screen.x = 1400.0;
    // The one that needs you comes first; Enter jumps to it, in this tab.
    assert_eq!(h.app.panes.agents(id).unwrap().selected, Some(AgentKey::Pane(other)));
    // Down past its card's Notes group (every agent with a folder has one) to the next agent.
    for _ in 0..4 {
        if h.app.panes.agents(id).unwrap().selected == Some(AgentKey::Pane(shell)) {
            break;
        }
        h.app.panes.agents_mut(id).unwrap().key(egui::Key::ArrowDown, egui::Modifiers::NONE);
    }
    assert_eq!(h.app.panes.agents(id).unwrap().selected, Some(AgentKey::Pane(shell)));
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Enter, egui::Modifiers::NONE);
    h.frames(1);
    h.frames(1);
    assert_eq!(h.app.focused_pane(), Some(shell), "jumped to the first tab's agent");
    assert_eq!(h.app.tabs.active(), 0);

    // Back on the second tab, the pane is saved with the session.
    h.app.show_tab(1);
    let s = h.app.snapshot_session().unwrap();
    let kinds: Vec<PaneKind> = s.tabs[1].root.leaves().iter().map(|p| p.kind).collect();
    assert_eq!(kinds, vec![PaneKind::Terminal, PaneKind::Agents]);

    // Ctrl+Shift+A again closes it, and focus goes back to the shell it came from.
    if let Some(t) = h.app.cur_tab_mut() {
        t.focused = id;
    }
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    assert!(!h.app.panes.has(PaneKind::Agents));
    assert_eq!(h.app.focused_pane(), Some(other));
}

#[test]
fn the_title_bar_label_opens_the_agents_tab() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1200.0, 800.0));
    h.frames(1);
    assert!(h.app.shows_agents_label());
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(h.app.tabs.home_shown());
    let id = h.app.focused_pane().unwrap();
    assert!(h.app.panes.agents(id).is_some(), "the Agents tab holds an Agents pane");
    assert!(!h.app.panes.has(PaneKind::Explorer));
    for width in [1200.0, 600.0] {
        h.screen.x = width;
        h.frames(1);
    }
    h.screen.x = 1200.0;
    // Clicking it again goes back to the terminal.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(!h.app.tabs.home_shown());
    assert!(h.app.panes.is_terminal(h.app.focused_pane().unwrap()));
    // An Agents tab on its own doesn't keep the window open.
    assert!(!h.app.home_keeps_window());
}

#[test]
fn explorer_mode_still_opens_files() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1200.0, 800.0));
    h.frames(1);
    h.app.toggle_explorer(&h.ctx);
    h.frames(1);
    let id = h.app.focused_pane().unwrap();
    assert!(h.app.panes.explorer(id).is_some());
    assert!(h.app.home_is_files() && !h.app.shows_agents_label());
    assert!(h.app.home_keeps_window());
}

#[test]
fn an_agent_on_an_ssh_host_opens_in_a_new_tab_attached_to_it() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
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
fn a_jump_the_app_cant_follow_lets_the_glass_go_back() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    let id = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);

    // An agent `focus_agent` finds but has nowhere to go for: not a pane, not Sub, not Remote.
    let key = remote_key("nex-test.invalid", "3fa91c0e");
    let local = Probe { pane: key, tab: None, reported: Some(Status::Working), source: Source::Local, ..probe(0, None, AgentKind::CLAUDE, "") };
    h.app.agents.tracker.update(vec![local], Instant::now());
    for width in [1400.0, 420.0] {
        h.screen.x = width;
        h.frames(1);
    }
    h.screen.x = 1400.0;
    assert_eq!(h.app.panes.agents(id).unwrap().selected, Some(key));

    let (tabs, focused) = (h.app.tabs.len(), h.app.focused_pane());
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Enter, egui::Modifiers::NONE);
    h.frames(1);
    h.frames(1);
    assert_eq!(h.app.tabs.len(), tabs, "opened nothing");
    assert_eq!(h.app.focused_pane(), focused, "moved nothing");
    assert_eq!(h.app.panes.agents(id).unwrap().jumping(), None, "so the jump is over");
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

#[test]
fn a_tab_keeps_its_terminals_name_while_its_agents_pane_has_focus() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let shell = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::NewTab);
    h.frames(1);
    h.app.show_tab(0);
    h.frames(1);

    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    let id = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    assert_eq!(h.app.focused_pane(), Some(id));
    assert_eq!(h.app.tab_header_pane(&h.app.tabs[0]), shell, "the header still names the shell");

    // Away and back, the Agents pane still focused: still the shell.
    h.app.show_tab(1);
    h.frames(1);
    h.app.show_tab(0);
    h.frames(1);
    assert_eq!(h.app.focused_pane(), Some(id));
    assert_eq!(h.app.tab_header_pane(&h.app.tabs[0]), shell);

    // With the shell gone, the tab is named after its Agents pane.
    h.app.close_pane(&h.ctx, shell);
    h.frames(1);
    assert_eq!(h.app.tab_header_pane(&h.app.tabs[0]), id);
    assert_eq!(h.app.pane_label(id).0, "Agents");
}

#[test]
fn the_agents_on_screen_are_marked_viewing_both_halves_of_a_split_and_where_a_card_jumped_not_from_the_agents_tab() {
    use crate::agents::model::{Seen, Viewing};
    use crate::pane::Axis;
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let left = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::Split(Axis::Horizontal));
    h.frames(1);
    let right = h.app.focused_pane().unwrap();
    assert_ne!(left, right);
    h.app.pending.push(Action::NewTab);
    h.frames(1);
    let other = h.app.focused_pane().unwrap();

    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    // Pretend the three shells run agents (opening the Agents tab polls, finding none).
    let pretend = |app: &mut crate::app::App| {
        let agents = vec![
            probe(left, Some(0), AgentKind::CLAUDE, "busy"),
            probe(right, Some(0), AgentKind::CODEX, "busy"),
            probe(other, Some(1), AgentKind::CLAUDE, "idle"),
        ];
        app.agents.tracker.update(agents, Instant::now());
    };
    let seen = |app: &crate::app::App, v: &Viewing, pane| v.of(app.agents.tracker.agents().iter().find(|a| a.pane == AgentKey::Pane(pane)).unwrap());

    // On the Agents tab, no terminal tab is on screen: nothing is viewed.
    h.app.show_tab(0);
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    let id = h.app.focused_pane().unwrap();
    assert!(h.app.panes.agents(id).is_some());
    pretend(&mut h.app);
    h.frames(1);
    let v = h.app.viewing(id);
    assert_eq!(v, Viewing::default());
    assert_eq!((seen(&h.app, &v, left), seen(&h.app, &v, right), seen(&h.app, &v, other)), (None, None, None));

    // Back in the first tab, its split: both its agents, the focused one first.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(!h.app.tabs.home_shown());
    let v = h.app.viewing(id);
    assert_eq!(seen(&h.app, &v, right), Some(Seen::Primary));
    assert_eq!(seen(&h.app, &v, left), Some(Seen::Shared));
    assert_eq!(seen(&h.app, &v, other), None);

    // A card jumps to the second tab's agent: in that tab, it's the one viewed; back on the
    // Agents tab, nothing is.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    h.app.panes.agents_mut(id).unwrap().selected = Some(AgentKey::Pane(other));
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Enter, egui::Modifiers::NONE);
    h.frames(1);
    h.frames(1);
    assert_eq!(h.app.focused_pane(), Some(other));
    assert!(!h.app.tabs.home_shown());
    pretend(&mut h.app);
    let v = h.app.viewing(id);
    assert_eq!(seen(&h.app, &v, other), Some(Seen::Primary));
    assert_eq!((seen(&h.app, &v, left), seen(&h.app, &v, right)), (None, None));
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(h.app.tabs.home_shown());
    pretend(&mut h.app);
    assert_eq!(h.app.viewing(id), Viewing::default());
    for width in [1400.0, 420.0] {
        h.screen.x = width;
        h.frames(1);
    }
    h.screen.x = 1400.0;
}

#[test]
fn a_pinned_agent_is_marked_viewing_and_pinned_on_every_tab() {
    use crate::agents::model::{Seen, Viewing};
    use crate::pane::Axis;
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let left = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::Split(Axis::Horizontal));
    h.frames(1);
    let pinned = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::ToggleSticky(pinned));
    h.frames(1);

    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let pretend = |app: &mut crate::app::App| {
        let agents = vec![probe(left, Some(0), AgentKind::CLAUDE, "busy"), probe(pinned, Some(0), AgentKind::CODEX, "busy")];
        app.agents.tracker.update(agents, Instant::now());
    };
    let seen = |app: &crate::app::App, v: &Viewing, pane| v.of(app.agents.tracker.agents().iter().find(|a| a.pane == AgentKey::Pane(pane)).unwrap());

    // In the terminal tab, the pinned pane is one of its panes like any other.
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    let split = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    pretend(&mut h.app);
    let v = h.app.viewing(split);
    assert_eq!(seen(&h.app, &v, pinned), Some(Seen::Primary));
    assert_eq!(seen(&h.app, &v, left), Some(Seen::Shared));
    assert_eq!(v.pinned, [pinned], "and says it's pinned");
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);

    // The Agents tab holds the pinned pane too: on screen there, so its card is marked (as
    // pinned); the other tab's agent isn't.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(h.app.tabs.home_shown());
    assert!(h.app.tabs.home().unwrap().contains(pinned));
    let id = h.app.tabs.home().unwrap().root.iter().find(|p| h.app.panes.agents(*p).is_some()).unwrap();
    pretend(&mut h.app);
    let v = h.app.viewing(id);
    assert!(seen(&h.app, &v, pinned).is_some());
    assert!(v.pinned(h.app.agents.tracker.agents().iter().find(|a| a.pane == AgentKey::Pane(pinned)).unwrap()));
    assert_eq!(seen(&h.app, &v, left), None);
    h.frames(1);

    // Back in the terminal tab, it's marked again.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(!h.app.tabs.home_shown());
    let v = h.app.viewing(id);
    assert_eq!(seen(&h.app, &v, pinned), Some(Seen::Primary));
}

#[test]
fn switching_to_the_agents_tab_clears_every_viewing_mark() {
    use crate::agents::model::{Seen, Viewing};
    use crate::pane::Axis;
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let left = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::Split(Axis::Horizontal));
    h.frames(1);
    let right = h.app.focused_pane().unwrap();

    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let pretend = |app: &mut crate::app::App| {
        let agents = vec![probe(left, Some(0), AgentKind::CLAUDE, "busy"), probe(right, Some(0), AgentKind::CODEX, "busy")];
        app.agents.tracker.update(agents, Instant::now());
    };
    let seen = |app: &crate::app::App, v: &Viewing, pane| v.of(app.agents.tracker.agents().iter().find(|a| a.pane == AgentKey::Pane(pane)).unwrap());

    // An Agents pane split beside the terminals marks both of them.
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    let split = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    pretend(&mut h.app);
    let v = h.app.viewing(split);
    assert_eq!(seen(&h.app, &v, right), Some(Seen::Primary));
    assert_eq!(seen(&h.app, &v, left), Some(Seen::Shared));

    // On the Agents tab, no Agents pane marks anything.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(h.app.tabs.home_shown());
    pretend(&mut h.app);
    h.frames(1);
    for id in h.app.panes.ids(PaneKind::Agents).collect::<Vec<_>>() {
        let v = h.app.viewing(id);
        assert_eq!(v, Viewing::default());
        assert_eq!((seen(&h.app, &v, left), seen(&h.app, &v, right)), (None, None));
    }
}

#[test]
fn a_card_jumped_to_from_the_agents_tab_is_not_left_highlighted() {
    use crate::agents::model::Viewing;
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let first = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::NewTab);
    h.frames(1);
    let second = h.app.focused_pane().unwrap();
    h.app.show_tab(0);
    h.frames(1);

    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let pretend = |app: &mut crate::app::App| {
        let agents = vec![probe(first, Some(0), AgentKind::CLAUDE, "busy"), probe(second, Some(1), AgentKind::CODEX, "busy")];
        app.agents.tracker.update(agents, Instant::now());
    };

    // On the Agents tab, the keyboard's highlight is on a card.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    let id = h.app.tabs.home().unwrap().root.iter().find(|p| h.app.panes.agents(*p).is_some()).unwrap();
    pretend(&mut h.app);
    h.frames(1);
    assert!(h.app.panes.agents(id).unwrap().highlighted().is_some());

    // Enter on the second tab's card swaps to that tab.
    h.app.panes.agents_mut(id).unwrap().selected = Some(AgentKey::Pane(second));
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Enter, egui::Modifiers::NONE);
    h.frames(1);
    h.frames(1);
    assert!(!h.app.tabs.home_shown());
    assert_eq!(h.app.focused_pane(), Some(second));
    assert_eq!(h.app.panes.agents(id).unwrap().highlighted(), None, "the card it jumped from isn't left ringed");

    // Back on the Agents tab, no card is ringed, neither as viewed nor as the highlight.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(h.app.tabs.home_shown());
    pretend(&mut h.app);
    h.frames(1);
    assert_eq!(h.app.viewing(id), Viewing::default());
    assert_eq!(h.app.panes.agents(id).unwrap().highlighted(), None);
    assert_eq!(h.app.panes.agents(id).unwrap().selected, Some(AgentKey::Pane(second)), "Enter still goes where it went");

    // A key brings the highlight back.
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::ArrowLeft, egui::Modifiers::NONE);
    assert!(h.app.panes.agents(id).unwrap().highlighted().is_some());
}

#[test]
fn on_the_agents_tab_a_terminal_opened_there_marks_its_ssh_agent_viewing_and_the_pinned_pane_too() {
    use crate::agents::model::{Seen, Viewing};
    use crate::pane::Axis;
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let shell = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::Split(Axis::Horizontal));
    h.frames(1);
    let pinned = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::ToggleSticky(pinned));
    h.frames(1);

    // On the Agents tab, open a terminal beside its Agents pane.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(h.app.tabs.home_shown());
    let id = h.app.focused_pane().unwrap();
    assert!(h.app.panes.agents(id).is_some());
    h.app.pending.push(Action::Split(Axis::Horizontal));
    h.frames(1);
    let term = h.app.focused_pane().unwrap();
    assert!(h.app.panes.is_terminal(term), "a terminal");
    assert!(h.app.tabs.home().unwrap().contains(term));

    // In it, Claude on an ssh host (shown by that pane); agents in the terminal tab's shell and
    // the pinned pane too.
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let target = crate::remote::SshTarget { opts: vec![], destination: "nex-test.invalid".into() };
    let key = remote_key("nex-test.invalid", "3fa91c0e");
    let pretend = |app: &mut crate::app::App| {
        let remote = Probe {
            pane: key,
            tab: None,
            reported: Some(Status::Working),
            source: Source::Remote {
                host: "nex-test.invalid".into(),
                target: target.clone(),
                session: "3fa91c0e".into(),
                pane: Some(term),
                asleep: false,
            },
            ..probe(0, None, AgentKind::CLAUDE, "")
        };
        let agents = vec![probe(shell, Some(0), AgentKind::CODEX, "busy"), probe(pinned, Some(0), AgentKind::CLAUDE, "busy"), remote];
        app.agents.tracker.update(agents, Instant::now());
    };
    let seen = |app: &crate::app::App, v: &Viewing, key| v.of(app.agents.tracker.agents().iter().find(|a| a.pane == key).unwrap());
    let marks = |app: &crate::app::App, v: &Viewing| (seen(app, v, key), seen(app, v, AgentKey::Pane(shell)), seen(app, v, AgentKey::Pane(pinned)));
    pretend(&mut h.app);
    h.frames(1);

    // The terminal has focus: its agent is the one viewed, with the pinned pane's beside it
    // (that pane is on this tab too); the other tab's shell isn't.
    assert_eq!(marks(&h.app, &h.app.viewing(id)), (Some(Seen::Primary), None, Some(Seen::Shared)));

    // Focus back on the Agents pane: still that terminal's agent, the one beside it.
    h.app.tabs.home_mut().unwrap().focused = id;
    h.frames(1);
    assert_eq!(marks(&h.app, &h.app.viewing(id)), (Some(Seen::Primary), None, Some(Seen::Shared)));
    for width in [1400.0, 420.0] {
        h.screen.x = width;
        h.frames(1);
    }
    h.screen.x = 1400.0;

    // Back in the terminal tab, its own panes are viewed, and the Agents tab's terminal isn't.
    h.app.pending.push(Action::ToggleAgentsTab);
    h.frames(1);
    assert!(!h.app.tabs.home_shown());
    pretend(&mut h.app);
    let v = h.app.viewing(id);
    assert_eq!(seen(&h.app, &v, key), None);
    assert!(seen(&h.app, &v, AgentKey::Pane(shell)).is_some() && seen(&h.app, &v, AgentKey::Pane(pinned)).is_some());
}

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

/// A host's watch losing its connection shows at the top of the Agents pane in the frame
/// that watch wakes, not at the next process poll (up to a second later).
#[test]
fn a_host_that_stops_answering_shows_in_the_frame_its_watch_wakes() {
    use crate::remote::host::{HostError, Snapshot, State};
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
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

/// The highlight takes the config's `accent`, and a reloaded config (a new `accent`) recolors
/// the Agents pane's selection glass in the next frame.
#[test]
fn a_reloaded_accent_tints_the_agents_panes_glass() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.pending.push(Action::ToggleAgents);
    h.frames(1);
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let agent = Probe { pane: remote_key("nex-test.invalid", "3fa91c0e"), reported: Some(Status::Idle), ..probe(0, None, AgentKind::CLAUDE, "") };
    h.app.agents.tracker.update(vec![agent], Instant::now());
    h.frames(3);
    // Fills in the accent's hue: pure red has no green or blue.
    let red_fills = |out: &egui::FullOutput| {
        fn walk(s: &egui::Shape, n: &mut usize) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, n)),
                egui::Shape::Rect(r) if r.fill.a() > 0 && r.fill.r() > 0 && r.fill.g() == 0 && r.fill.b() == 0 => *n += 1,
                _ => {}
            }
        }
        let mut n = 0;
        out.shapes.iter().for_each(|s| walk(&s.shape, &mut n));
        n
    };
    let before = h.frame(vec![]);
    assert_eq!(red_fills(&before), 0, "the default accent isn't red");
    // What `reload_config` does: the newly read config replaces the old.
    let cfg = Config::parse("accent = #ff0000\n", "config");
    assert!(cfg.warnings.is_empty());
    h.app.cfg = cfg;
    let after = h.frame(vec![]);
    assert!(red_fills(&after) > 0, "the selection's glass is tinted the new accent");
}
