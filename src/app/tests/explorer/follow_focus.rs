//! `follow_focus` does its work only when something it depends on changed.

use std::time::Instant;

use egui::Vec2;

use crate::app::tests::{TempDir, TestApp};
use crate::config::Config;
use crate::session::PaneKind;

/// An app with a shell and a Changes pane beside it.
fn with_changes() -> (TestApp, crate::pane::PaneId, crate::pane::PaneId) {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let shell = h.app.focused_pane().unwrap();
    h.app.split_diff(&h.ctx, shell, crate::pane::Axis::Horizontal);
    let diff = h.app.panes.ids(PaneKind::Diff).next().unwrap();
    (h, shell, diff)
}

#[test]
fn an_unchanged_frame_does_no_follow_work() {
    let (mut h, _, _) = with_changes();
    h.frames(3);
    assert!(!h.app.follow_focus());
    assert!(!h.app.follow_focus());
    h.frames(3);
    assert!(!h.app.follow_focus());
}

#[test]
fn focus_change_reruns_and_follows() {
    let (mut h, shell, diff) = with_changes();
    let a = TempDir::new("follow-a");
    h.app.panes.terminal_mut(shell).unwrap().cwd = Some(a.to_path_buf());
    h.app.cur_tab_mut().unwrap().focused = shell;
    assert!(h.app.follow_focus());
    assert_eq!(h.app.panes.diff(diff).unwrap().dir, a.to_path_buf());
    assert!(!h.app.follow_focus());
}

#[test]
fn cwd_change_reruns() {
    let (mut h, shell, diff) = with_changes();
    let a = TempDir::new("follow-a");
    let b = TempDir::new("follow-b");
    h.app.panes.terminal_mut(shell).unwrap().cwd = Some(a.to_path_buf());
    h.app.cur_tab_mut().unwrap().focused = shell;
    assert!(h.app.follow_focus());
    h.app.panes.terminal_mut(shell).unwrap().cwd = Some(b.to_path_buf());
    assert!(h.app.follow_focus());
    assert_eq!(h.app.panes.diff(diff).unwrap().dir, b.to_path_buf());
}

#[test]
fn no_changes_pane_clears_the_key() {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    assert!(!h.app.follow_focus());
    assert_eq!(h.app.panes.followed, None);
}

#[test]
#[ignore = "measures; run with --ignored --nocapture"]
fn follow_focus_timing() {
    let (mut h, _, _) = with_changes();
    h.open_tabs(3);
    h.frames(2);
    h.app.follow_focus();
    const N: u32 = 10_000;
    let t = Instant::now();
    for _ in 0..N {
        h.app.follow_focus();
    }
    let after = t.elapsed().as_nanos() / u128::from(N);
    // Before: the work itself, every frame, as follow_focus did before it kept a key.
    let t = Instant::now();
    for _ in 0..N {
        h.app.follow_tabs();
    }
    let before = t.elapsed().as_nanos() / u128::from(N);
    eprintln!("follow_focus: {after} ns/call with the key, {before} ns/call doing the work");
}
