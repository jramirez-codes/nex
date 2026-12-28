//! Which agents the Agents pane marks as "viewing": the ones on screen (both halves of a split,
//! a pinned pane, a terminal on the Agents tab), and none once a card's mark or highlight
//! should be gone.

use std::time::{Duration, Instant};

use egui::Vec2;

use crate::agents::model::{AgentKey, AgentKind, Probe, Seen, Source, Status, Viewing, remote_key};
use crate::app::actions::Action;
use crate::app::tests::TestApp;
use crate::app::tests::agents::probe;
use crate::config::Config;
use crate::pane::{Axis, PaneId};
use crate::session::PaneKind;

/// An app with two shells split side by side: the app, the left pane and the right one, which
/// has focus.
fn two_shells() -> (TestApp, PaneId, PaneId) {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let left = h.app.focused_pane().unwrap();
    h.app.pending.push(Action::Split(Axis::Horizontal));
    h.frames(1);
    let right = h.app.focused_pane().unwrap();
    (h, left, right)
}

/// How `v` marks the agent running in `pane`.
fn seen(app: &crate::app::App, v: &Viewing, pane: PaneId) -> Option<Seen> {
    v.of(app.agents.tracker.agents().iter().find(|a| a.pane == AgentKey::Pane(pane)).unwrap())
}

#[test]
fn the_agents_on_screen_are_marked_viewing_both_halves_of_a_split_and_where_a_card_jumped_not_from_the_agents_tab() {
    let (mut h, left, right) = two_shells();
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
    let (mut h, left, pinned) = two_shells();
    h.app.pending.push(Action::ToggleSticky(pinned));
    h.frames(1);

    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let pretend = |app: &mut crate::app::App| {
        let agents = vec![probe(left, Some(0), AgentKind::CLAUDE, "busy"), probe(pinned, Some(0), AgentKind::CODEX, "busy")];
        app.agents.tracker.update(agents, Instant::now());
    };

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
    let (mut h, left, right) = two_shells();

    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let pretend = |app: &mut crate::app::App| {
        let agents = vec![probe(left, Some(0), AgentKind::CLAUDE, "busy"), probe(right, Some(0), AgentKind::CODEX, "busy")];
        app.agents.tracker.update(agents, Instant::now());
    };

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
    assert_eq!(h.app.panes.agents(id).unwrap().highlighted(), None, "not before a key moves it");
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Home, egui::Modifiers::NONE);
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
    let (mut h, shell, pinned) = two_shells();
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
