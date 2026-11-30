//! A session snapshotted, restored into a fresh window, and snapshotted again comes back the same.

use egui::Pos2;

use crate::app::App;
use crate::app::tests::{DESKTOP, TempDir, TestApp};
use crate::pane::Axis;
use crate::session::{PaneKind, PaneNode, PaneState, Session, TabState};

/// A window that never touches the real session file, restoring `s` on its first frame.
fn restored(s: Session) -> TestApp {
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(s), DESKTOP);
    win.frames(3);
    win
}

fn leaf(kind: PaneKind, cwd: &std::path::Path, font_size: Option<f32>) -> PaneNode {
    PaneNode::Leaf(PaneState { kind, cwd: Some(cwd.to_path_buf()), font_size, command: None, sticky: None })
}

#[test]
fn snapshot_restore_round_trip() {
    let dir = TempDir::new("session");
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let (a, b) = (a.canonicalize().unwrap(), b.canonicalize().unwrap());
    let split = |axis, ratio, x, y| PaneNode::Split { axis, ratio, a: Box::new(x), b: Box::new(y) };
    let s = Session {
        tabs: vec![
            TabState { root: leaf(PaneKind::Terminal, &a, None), focused: 0, zoomed: false },
            TabState {
                root: split(
                    Axis::Horizontal,
                    0.3,
                    leaf(PaneKind::Terminal, &b, Some(18.0)),
                    split(Axis::Vertical, 0.6, leaf(PaneKind::Explorer, &a, None), leaf(PaneKind::Terminal, &a, None)),
                ),
                focused: 2,
                zoomed: true,
            },
        ],
        active: 1,
        explorer: Some(TabState {
            root: split(Axis::Vertical, 0.5, leaf(PaneKind::Explorer, &b, None), leaf(PaneKind::Explorer, &a, Some(20.0))),
            focused: 1,
            zoomed: false,
        }),
        explorer_active: false,
    };
    let win = restored(s.clone());
    assert_eq!(win.app.tabs.len(), 2);
    assert_eq!(win.app.snapshot_session(), Some(s.clone()));

    // Missing folders fall back to home; a session that can't open anything opens nothing.
    let gone = dir.join("gone");
    let lost = Session {
        tabs: vec![],
        active: 0,
        explorer: Some(TabState { root: leaf(PaneKind::Explorer, &gone, None), focused: 0, zoomed: false }),
        explorer_active: true,
    };
    let win = restored(lost);
    let snap = win.app.snapshot_session().unwrap();
    assert!(snap.explorer_active);
    let PaneNode::Leaf(p) = &snap.explorer.unwrap().root else { panic!("not a leaf") };
    assert_eq!(p.cwd, crate::platform::home_dir());
}

/// One saved terminal tab in `dir`.
fn one_shell(dir: &std::path::Path) -> Session {
    Session {
        tabs: vec![TabState { root: leaf(PaneKind::Terminal, dir, None), focused: 0, zoomed: false }],
        active: 0,
        explorer: None,
        explorer_active: false,
    }
}

// The checks below flip `save_session` on only after the last frame, so no test touches the
// real session file.

#[test]
fn a_window_that_never_opened_a_tab_keeps_the_session() {
    let cfg = crate::config::Config { command: Some("/nonexistent/nex-test-shell".into()), ..Default::default() };
    let mut win = TestApp::restoring(cfg, Some(one_shell(&std::env::temp_dir())), DESKTOP);
    win.frames(3);
    assert!(win.app.tabs.is_empty(), "the shell was expected to fail to spawn");
    win.app.session.save_session = true;
    win.app.session.closed_by_user = true;
    assert!(win.app.keeps_session());
    assert!(!win.app.forgets_session_when_empty());
}

#[test]
fn closing_the_last_tab_forgets_the_session_unless_restore_is_off() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    assert!(win.app.session.had_tabs);
    win.app.session.save_session = true;
    win.app.session.closed_by_user = true;
    assert!(win.app.forgets_session_when_empty());
    // Shells dying on their own (a logout) don't count as the user closing them.
    win.app.session.closed_by_user = false;
    assert!(!win.app.forgets_session_when_empty());
    // restore-session = false: the file is neither written nor removed.
    win.app.session.closed_by_user = true;
    win.app.cfg.restore_session = false;
    assert!(!win.app.keeps_session());
    assert!(!win.app.forgets_session_when_empty());
}

/// Pane `id`'s shell ends, `typed` whether the user had just typed into it (`exit`).
fn shell_exits(win: &mut TestApp, id: crate::pane::PaneId, typed: bool) {
    let long_ago = std::time::Instant::now() - std::time::Duration::from_secs(60);
    let t = win.app.panes.terminal_mut(id).unwrap();
    t.last_input = if typed { std::time::Instant::now() } else { long_ago };
    win.app.session.last_user_input = Some(if typed { std::time::Instant::now() } else { long_ago });
    t.exited = true;
    win.frames(1);
}

/// What the window would do with the session file now, as if it held the lock:
/// `(keeps writing it, removes it on emptying)`. `save_session` is only on while asking, so
/// no frame ever touches the real file.
fn file_policy(app: &mut App) -> (bool, bool) {
    app.session.save_session = true;
    let policy = (app.keeps_session(), app.forgets_session_when_empty());
    app.session.save_session = false;
    policy
}

fn terminals(app: &App) -> Vec<crate::pane::PaneId> {
    app.tabs.iter().flat_map(|t| t.root.panes()).filter(|id| app.panes.is_terminal(*id)).collect()
}

#[test]
fn a_lone_shell_killed_keeps_the_session() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    let id = terminals(&win.app)[0];
    shell_exits(&mut win, id, false);
    assert!(win.app.tabs.is_empty());
    assert_eq!(file_policy(&mut win.app), (false, false));
}

#[test]
fn staggered_shell_deaths_never_shrink_the_session() {
    let dir = std::env::temp_dir();
    let files = TabState { root: leaf(PaneKind::Explorer, &dir, None), focused: 0, zoomed: false };
    let mut s = one_shell(&dir);
    s.tabs.push(s.tabs[0].clone());
    s.explorer = Some(files);
    let mut win = restored(s);
    let ids = terminals(&win.app);
    assert_eq!(ids.len(), 2);
    shell_exits(&mut win, ids[0], false);
    // Polls go by: the smaller layout is never written.
    win.app.timers.last_proc_poll = std::time::Instant::now() - std::time::Duration::from_secs(2);
    win.frames(3);
    assert_eq!(file_policy(&mut win.app), (false, false));
    shell_exits(&mut win, ids[1], false);
    assert!(win.app.tabs.is_empty() && win.app.home_tab.is_some());
    assert_eq!(file_policy(&mut win.app), (false, false));
    // The user is back (a click): the session follows the window again.
    let click = egui::Event::PointerButton {
        pos: Pos2::new(600.0, 400.0),
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Default::default(),
    };
    win.frame(vec![click]);
    assert!(file_policy(&mut win.app).0);
}

#[test]
fn exit_typed_in_the_last_shell_starts_fresh() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    let id = terminals(&win.app)[0];
    shell_exits(&mut win, id, true);
    assert!(win.app.tabs.is_empty());
    assert_eq!(file_policy(&mut win.app), (true, true));
}

#[test]
fn only_close_actions_count_as_the_user_closing() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    win.app.session.session_suspended = true;
    win.app.pending.push(crate::app::actions::Action::ReloadConfig);
    win.frames(1);
    assert!(!win.app.session.closed_by_user && win.app.session.session_suspended);
    win.app.pending.push(crate::app::actions::Action::CloseTab(0));
    win.frames(1);
    assert!(win.app.tabs.is_empty());
    assert_eq!(file_policy(&mut win.app), (true, true));
}

/// Run frames until `done` holds (the shell and its programs run in real time), or panic.
#[cfg(unix)]
fn frames_until(win: &mut TestApp, what: &str, mut done: impl FnMut(&mut App) -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while !done(&mut win.app) {
        assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(std::time::Duration::from_millis(50));
        win.frames(1);
    }
}

#[cfg(unix)]
#[test]
fn a_running_command_is_saved_and_run_again() {
    let dir = TempDir::new("session-cmd");
    let marker = dir.join("ran");
    let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // Leaves a mark, then keeps running as the shell's foreground job.
    let cmd = argv(&["sh", "-c", &format!("echo it\\'s > '{}' && exec sleep 30", marker.display())]);
    let mut s = one_shell(&dir);
    let PaneNode::Leaf(p) = &mut s.tabs[0].root else { unreachable!() };
    p.command = Some(cmd);

    let mut win = restored(s);
    let id = terminals(&win.app)[0];
    frames_until(&mut win, "the restored command to run", |_| marker.exists());
    assert_eq!(std::fs::read_to_string(&marker).unwrap().trim(), "it's");

    // What the shell is running now is what the next session saves.
    frames_until(&mut win, "sleep in the foreground", |app| {
        let t = app.panes.terminal_mut(id).unwrap();
        t.refresh_process_info();
        t.running_command(crate::agents::local::resume_command).is_some_and(|c| c == argv(&["sleep", "30"]))
    });
    let snap = win.app.snapshot_session().unwrap();
    assert_eq!(snap.tabs[0].root.leaves()[0].command, Some(argv(&["sleep", "30"])));

    // Interrupted, the pane is back at its prompt and saves no command.
    win.app.panes.terminal(id).unwrap().write(&b"\x03"[..]);
    frames_until(&mut win, "the prompt", |app| {
        let t = app.panes.terminal_mut(id).unwrap();
        t.refresh_process_info();
        t.running_command(crate::agents::local::resume_command).is_none()
    });
    assert_eq!(win.app.snapshot_session().unwrap().tabs[0].root.leaves()[0].command, None);
}
