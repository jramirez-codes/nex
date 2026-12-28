//! The Agents pane itself: Ctrl+Shift+A opens it beside the focused pane and closes it again;
//! it draws (empty, and full of agents at every width), jumps to an agent, comes back with the
//! session, leaves the tab named after its terminal and takes the config's accent. The title
//! bar's label opens the Agents tab, while `--explorer` still gets Files.

use std::time::{Duration, Instant};

use egui::Vec2;

use crate::agents::model::{AgentKey, AgentKind, Probe, Source, Status, remote_key};
use crate::app::actions::Action;
use crate::app::tests::TestApp;
use crate::app::tests::agents::{probe, shell_with_agents_pane};
use crate::config::Config;
use crate::session::PaneKind;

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
fn a_jump_the_app_cant_follow_lets_the_glass_go_back() {
    let mut h = shell_with_agents_pane();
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

/// The highlight takes the config's `accent`, and a reloaded config (a new `accent`) recolors
/// the Agents pane's selection glass in the next frame.
#[test]
fn a_reloaded_accent_tints_the_agents_panes_glass() {
    let mut h = shell_with_agents_pane();
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let agent = Probe { pane: remote_key("nex-test.invalid", "3fa91c0e"), reported: Some(Status::Idle), ..probe(0, None, AgentKind::CLAUDE, "") };
    h.app.agents.tracker.update(vec![agent], Instant::now());
    h.frames(1);
    // No agent is on screen, so the glass is the keyboard's highlight.
    let id = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    h.app.panes.agents_mut(id).unwrap().key(egui::Key::Home, egui::Modifiers::NONE);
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
