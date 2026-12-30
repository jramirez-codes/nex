//! Tests for opening Agents panes and the Agents tab, what an Agents pane marks Viewing, and
//! jumping to an agent.

use egui::Vec2;

use super::follower_command;
use crate::agents::model::AgentKey;
use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::Pane;
use crate::app::workspace::tabs::tab::Tab;
use crate::config::Config;
use crate::file_explorer::FileExplorer;
use crate::pane::{Axis, PaneKind};

fn window() -> TestApp {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h
}

#[test]
fn home_label_and_keep_window() {
    let mut h = window();
    assert!(h.app.tabs.home().is_none());
    assert!(h.app.shows_agents_label());
    assert!(!h.app.home_is_files());
    assert!(!h.app.home_keeps_window());

    h.app.toggle_agents_tab();
    assert!(h.app.shows_agents_label());
    assert!(!h.app.home_keeps_window(), "a lone Agents pane has nothing to watch");

    let mut h = window();
    let dir = TempDir::new("agents-home");
    let id = h.app.add_pane(Pane::Explorer(FileExplorer::new(dir.path().to_path_buf())), None);
    h.app.tabs.set_home(Tab::new(id, id));
    assert!(h.app.home_is_files());
    assert!(!h.app.shows_agents_label());
    assert!(h.app.home_keeps_window());
}

#[test]
fn toggle_agents_tab_opens_once_and_goes_back() {
    let mut h = window();
    h.app.toggle_agents_tab();
    assert!(h.app.tabs.home_shown());
    assert_eq!(h.app.panes.ids(PaneKind::Agents).count(), 1);

    h.app.toggle_agents_tab();
    assert!(!h.app.tabs.home_shown());
    assert!(h.app.panes.is_terminal(h.app.focused_pane().unwrap()));

    h.app.toggle_agents_tab();
    assert!(h.app.tabs.home_shown());
    assert_eq!(h.app.panes.ids(PaneKind::Agents).count(), 1);
}

#[test]
fn toggle_agents_tab_reuses_a_pinned_agents_pane() {
    let mut h = window();
    let shell = h.app.focused_pane().unwrap();
    let ctx = h.ctx.clone();
    h.app.split_agents(&ctx, shell, Axis::Horizontal);
    let pinned = h.app.focused_pane().unwrap();
    assert!(h.app.panes.agents(pinned).is_some());
    h.app.toggle_sticky(&ctx, pinned);
    assert_eq!(h.app.sticky.ids(), vec![pinned]);

    h.app.toggle_agents_tab();
    assert!(h.app.tabs.home_shown());
    assert_eq!(h.app.panes.ids(PaneKind::Agents).count(), 1);
    assert_eq!(h.app.tabs.home().unwrap().focused, pinned);
}

#[test]
fn split_and_toggle_agents_sets_origin_and_focus_back() {
    let mut h = window();
    let shell = h.app.focused_pane().unwrap();
    let ctx = h.ctx.clone();
    h.app.split_agents(&ctx, shell, Axis::Horizontal);
    let id = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    assert_eq!(h.app.panes.agents(id).unwrap().origin, Some(shell));
    assert_eq!(h.app.focused_pane(), Some(id));

    h.app.toggle_agents(&ctx);
    assert!(!h.app.panes.has(PaneKind::Agents));
    assert_eq!(h.app.focused_pane(), Some(shell));
}

#[test]
fn viewing_marks_the_tabs_terminals() {
    let mut h = window();
    let t1 = h.app.focused_pane().unwrap();
    let ctx = h.ctx.clone();
    h.app.split(&ctx, t1, Axis::Horizontal);
    let t2 = h.app.focused_pane().unwrap();
    h.app.split_agents(&ctx, t2, Axis::Vertical);
    let agents = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    assert_ne!(t1, t2);

    h.app.cur_tab_mut().unwrap().focused = t2;
    let v = h.app.viewing(agents);
    assert_eq!(v.primary, Some(t2));
    assert!(v.panes.contains(&t1) && v.panes.contains(&t2) && !v.panes.contains(&agents));
    assert_eq!(v.panes.len(), 2);
    assert!(v.pinned.is_empty());

    h.app.cur_tab_mut().unwrap().focused = agents;
    assert_eq!(h.app.viewing(agents).primary, Some(t2), "the pane it was opened from");

    let tab = h.app.cur_tab_mut().unwrap();
    tab.focused = t2;
    tab.zoomed = true;
    assert_eq!(h.app.viewing(agents).panes, vec![t2]);
}

#[test]
fn viewing_without_a_tab_is_empty() {
    let h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    // No frame has run: the first tab isn't open yet.
    assert!(h.app.cur_tab().is_none());
    assert_eq!(h.app.viewing(1), Default::default());
}

#[test]
fn focus_pane_switches_tab_and_unzooms() {
    let mut h = window();
    let first = h.app.focused_pane().unwrap();
    h.open_tabs(1);
    let second = h.app.focused_pane().unwrap();
    assert_ne!(first, second);
    h.app.tabs[0].zoomed = true;
    assert_eq!(h.app.tabs.shown_tab(), Some(1));

    h.app.focus_pane(first);
    assert_eq!(h.app.tabs.shown_tab(), Some(0));
    assert_eq!(h.app.focused_pane(), Some(first));
    assert!(!h.app.cur_tab().unwrap().zoomed);

    h.app.focus_pane(9999);
    assert_eq!(h.app.tabs.shown_tab(), Some(0));
    assert_eq!(h.app.focused_pane(), Some(first));
}

#[test]
fn focus_agent_on_a_pane_key_focuses_that_pane() {
    let mut h = window();
    let first = h.app.focused_pane().unwrap();
    h.open_tabs(1);
    assert_eq!(h.app.tabs.shown_tab(), Some(1));
    let ctx = h.ctx.clone();

    h.app.focus_agent(&ctx, AgentKey::Pane(first));
    assert_eq!(h.app.tabs.shown_tab(), Some(0));
    assert_eq!(h.app.focused_pane(), Some(first));

    let tabs = h.app.tabs.len();
    h.app.focus_agent(&ctx, AgentKey::Remote(0xdead_beef));
    assert_eq!(h.app.tabs.len(), tabs);
    assert_eq!(h.app.tabs.shown_tab(), Some(0));
    assert_eq!(h.app.focused_pane(), Some(first));
}

#[test]
fn detach_notice_is_none_for_a_local_shell() {
    let mut h = window();
    let shell = h.app.focused_pane().unwrap();
    assert_eq!(h.app.detach_notice(shell), None);
    let ctx = h.ctx.clone();
    h.app.split_agents(&ctx, shell, Axis::Horizontal);
    let agents = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    assert_eq!(h.app.detach_notice(agents), None);
}

#[test]
fn follower_command_in_tests_is_a_stand_in() {
    let cmd = follower_command("/t.jsonl").unwrap();
    assert_eq!(cmd.last().map(String::as_str), Some("--follow-subagent=/t.jsonl"));
}
