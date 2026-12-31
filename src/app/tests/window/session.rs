//! A session snapshotted, restored into a fresh window, and snapshotted again comes back the same.

use egui::Pos2;

use crate::app::App;
use crate::app::tests::{DESKTOP, SETTLE, TempDir, TestApp};
use crate::pane::Axis;
use crate::session::{PaneKind, PaneNode, PaneState, Session, TabState};

/// A window that never touches the real session file, restoring `s` on its first frame.
fn restored(s: Session) -> TestApp {
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(s), DESKTOP);
    win.frames(3);
    win
}

fn leaf(kind: PaneKind, cwd: &std::path::Path, font_size: Option<f32>) -> PaneNode {
    PaneNode::Leaf(PaneState { kind, cwd: Some(cwd.to_path_buf()), font_size, command: None, sticky: None, place: None, note: None, note_host: None })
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

#[test]
fn a_lone_shell_killed_keeps_the_session() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    let id = win.terminals()[0];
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
    let ids = win.terminals();
    assert_eq!(ids.len(), 2);
    shell_exits(&mut win, ids[0], false);
    // Polls go by: the smaller layout is never written.
    win.app.timers.last_proc_poll = std::time::Instant::now() - std::time::Duration::from_secs(2);
    win.frames(3);
    assert_eq!(file_policy(&mut win.app), (false, false));
    shell_exits(&mut win, ids[1], false);
    assert!(win.app.tabs.is_empty() && win.app.tabs.home().is_some());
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
    let id = win.terminals()[0];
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
    let id = win.terminals()[0];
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

/// OpenCode says in its output which conversation it is in: that is the one its pane is
/// restored into, with the prompt it was started with left out. Before its first turn it is
/// started as it was.
#[cfg(unix)]
#[test]
fn an_opencode_pane_is_restored_into_its_conversation() {
    use nex_host::clis::OPENCODE;
    let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    // A stand-in: prints what OpenCode does, then waits under its name. (Its `30` reads as a
    // relative folder, which isn't kept.)
    let after = |name: &str, says: &str| {
        let dir = TempDir::new(name);
        let mut s = one_shell(&dir);
        let PaneNode::Leaf(p) = &mut s.tabs[0].root else { unreachable!() };
        p.command = Some(argv(&["bash", "-c", &format!("printf '{says}'; exec -a /snap/opencode/7/bin/opencode sleep 30")]));
        let mut win = restored(s);
        let id = win.terminals()[0];
        frames_until(&mut win, "opencode in the foreground", |app| {
            let t = app.panes.terminal_mut(id).unwrap();
            t.refresh_process_info();
            t.program_report(OPENCODE).is_some() && t.foreground_job().is_some_and(|(_, a)| nex_host::clis::detect(a) == Some(OPENCODE))
        });
        let said = win.app.panes.terminal(id).unwrap().program_report(OPENCODE).unwrap();
        (said.status.unwrap(), win.app.snapshot_session().unwrap().tabs[0].root.leaves()[0].command.clone().unwrap())
    };
    let idle = r"\033]7501;state=idle:app=opencode\033\\\033]0;OC | x\007";
    let (status, command) = after("opencode-new", idle);
    assert_eq!((status.as_str(), command), ("idle", argv(&["/snap/bin/opencode"])));
    let turn = format!(r"{idle}\033]7501;state=blocked:id=ses_1:app=opencode:title=eA==\033\\");
    let (status, command) = after("opencode-turn", &turn);
    assert_eq!((status.as_str(), command), ("blocked", argv(&["/snap/bin/opencode", "--session", "ses_1"])));
}

/// `n` terminal tabs in `dir`, each a three-pane split (leaf, then a split of two), tab `i`
/// focused on leaf 1; `active` shows.
fn terminal_tabs(dir: &std::path::Path, n: usize, active: usize) -> Session {
    let split = |axis, x, y| PaneNode::Split { axis, ratio: 0.5, a: Box::new(x), b: Box::new(y) };
    let tab = || TabState {
        root: split(
            Axis::Horizontal,
            leaf(PaneKind::Terminal, dir, None),
            split(Axis::Vertical, leaf(PaneKind::Terminal, dir, None), leaf(PaneKind::Terminal, dir, None)),
        ),
        focused: 1,
        zoomed: false,
    };
    Session { tabs: (0..n).map(|_| tab()).collect(), active, explorer: None, explorer_active: false }
}

/// Whether every pane of terminal tab `i` exists, and whether none does.
fn tab_built(app: &App, i: usize) -> (bool, bool) {
    let ids = app.tabs.iter().nth(i).unwrap().root.panes();
    (ids.iter().all(|&id| app.panes.get(id).is_some()), ids.iter().all(|&id| app.panes.get(id).is_none()))
}

fn dir_of(name: &str) -> (TempDir, std::path::PathBuf) {
    let dir = TempDir::new(name);
    let path = dir.canonicalize().unwrap();
    (dir, path)
}

#[test]
fn only_the_shown_tab_opens_before_the_first_frame() {
    let (_guard, dir) = dir_of("session-lazy");
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(terminal_tabs(&dir, 3, 1)), DESKTOP);
    win.frames(1);
    assert_eq!(win.app.tabs.len(), 3);
    assert_eq!(tab_built(&win.app, 1), (true, false), "the shown tab is built");
    assert_eq!(tab_built(&win.app, 0), (false, true), "the others wait");
    assert_eq!(tab_built(&win.app, 2), (false, true));
    win.frames(SETTLE);
    assert!((0..3).all(|i| tab_built(&win.app, i).0));
    assert!(win.app.session.pending.is_empty());
}

#[test]
fn lazy_restore_keeps_ids_and_layout() {
    let (_guard, dir) = dir_of("session-ids");
    // Every tab shares the pinned pane (number 0); the shown tab is 1, so it opens it.
    let pin = || {
        PaneNode::Leaf(PaneState {
            kind: PaneKind::Explorer,
            cwd: Some(dir.clone()),
            font_size: None,
            command: None,
            sticky: Some(0),
            place: None,
            note: None,
            note_host: None,
        })
    };
    let mut s = terminal_tabs(&dir, 3, 1);
    s.explorer = Some(TabState { root: leaf(PaneKind::Explorer, &dir, Some(20.0)), focused: 0, zoomed: false });
    for t in s.tabs.iter_mut().chain(&mut s.explorer) {
        let root = std::mem::replace(&mut t.root, pin());
        t.root = PaneNode::Split { axis: Axis::Horizontal, ratio: 0.6, a: Box::new(root), b: Box::new(pin()) };
    }
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(s.clone()), DESKTOP);
    win.frames(SETTLE);
    // Eagerly: tab 0 leaves 1 2 3, the pin 4... the ids go in order, a tab's own after its leaves.
    // Tab 0: 1 2 3, pin 4, tab id 5. Tab 1: 6 7 8, pin 4 again, tab id 9. Tab 2: 10 11 12, pin 4, tab id 13.
    // Files tab: 14, pin 4, tab id 15.
    let panes: Vec<(u64, Vec<u64>, u64)> = win.app.tabs.iter().map(|t| (t.uid, t.root.panes(), t.focused)).collect();
    assert_eq!(panes, vec![(5, vec![1, 2, 3, 4], 2), (9, vec![6, 7, 8, 4], 7), (13, vec![10, 11, 12, 4], 11)]);
    let home = win.app.tabs.home().unwrap();
    assert_eq!((home.uid, home.root.panes(), home.focused), (15, vec![14, 4], 14));
    assert_eq!(win.app.sticky.ids(), vec![4]);
    assert_eq!(win.app.next_id, 16);
    assert_eq!(win.app.snapshot_session(), Some(s));
}

#[test]
fn showing_a_pending_tab_opens_it_at_once() {
    let (_guard, dir) = dir_of("session-show");
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(terminal_tabs(&dir, 3, 1)), DESKTOP);
    win.frames(1);
    assert_eq!(tab_built(&win.app, 2), (false, true));
    win.pass(|app, _| app.tabs.show(2));
    win.frames(1);
    assert_eq!(tab_built(&win.app, 2), (true, false), "built before it was drawn");
    // The two a frame went to the tab before it: it isn't done.
    assert!(!tab_built(&win.app, 0).0);
}

#[test]
fn a_snapshot_during_restore_describes_pending_panes() {
    let (_guard, dir) = dir_of("session-pending");
    let s = terminal_tabs(&dir, 3, 1);
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(s.clone()), DESKTOP);
    win.frames(1);
    assert_eq!(tab_built(&win.app, 0), (false, true));
    assert_eq!(win.app.snapshot_session(), Some(s));
}

#[test]
fn autosave_skips_work_while_nothing_changed() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    win.app.session.save_session = true;
    win.app.session.dirty = false;
    let before = win.app.session.snapshots.get();
    win.app.autosave_session();
    assert_eq!(win.app.session.snapshots.get(), before);
    assert!(!win.app.session.autosave.running());
    win.app.session.save_session = false;
}

/// How long `autosave_session` holds the UI thread, as it was and as it is: run with
/// `cargo test -p nex --lib autosave_ui_thread -- --ignored --nocapture`.
#[test]
#[ignore = "measures; prints the numbers"]
fn autosave_ui_thread_time() {
    let dir = TempDir::new("session-measure");
    let mut win = TestApp::with_tabs(crate::config::Config::default(), DESKTOP, 8);
    let file = dir.join("session.json");
    let runs = 20;
    let mut inline = std::time::Duration::ZERO;
    let mut handed_off = std::time::Duration::ZERO;
    for _ in 0..runs {
        // Before: snapshot, two serializations and an fsynced write, all inline.
        let t = std::time::Instant::now();
        let s = win.app.snapshot_session().unwrap();
        let _ = s.to_json();
        let json = s.to_json();
        let mut f = std::fs::File::create(&file).unwrap();
        std::io::Write::write_all(&mut f, json.as_bytes()).unwrap();
        f.sync_all().unwrap();
        inline += t.elapsed();
        // After: the snapshot and starting the job.
        win.app.session.save_session = true;
        win.app.session.dirty = true;
        let t = std::time::Instant::now();
        win.app.autosave_with(|_, _| Ok(false));
        handed_off += t.elapsed();
        win.app.session.save_session = false;
        while win.app.session.autosave.running() {
            win.frames(1);
        }
    }
    println!("autosave on the UI thread, {} terminal tabs: before {:?}, after {:?}", win.app.tabs.len(), inline / runs, handed_off / runs);
}

#[test]
fn a_pane_that_fails_to_open_leaves_the_tab_as_it_is_now() {
    use crate::app::workspace::layout::Node;
    let (_guard, dir) = dir_of("session-failed");
    // Every shell fails to spawn: the shown tab is a Files pane alone; the other's terminal fails.
    let cfg = crate::config::Config { command: Some("/nonexistent/nex-test-shell".into()), ..Default::default() };
    let split = |ratio, x, y| PaneNode::Split { axis: Axis::Horizontal, ratio, a: Box::new(x), b: Box::new(y) };
    let explorer = || leaf(PaneKind::Explorer, &dir, None);
    let s = Session {
        tabs: vec![
            TabState { root: explorer(), focused: 0, zoomed: false },
            TabState { root: split(0.5, split(0.5, explorer(), explorer()), leaf(PaneKind::Terminal, &dir, None)), focused: 2, zoomed: false },
        ],
        active: 0,
        explorer: None,
        explorer_active: false,
    };
    let mut win = TestApp::restoring(cfg, Some(s), DESKTOP);
    win.frames(1);
    // Changed while its panes wait: the inner split is dragged.
    win.pass(|app, _| {
        let Node::Split { a, .. } = &mut app.tabs.get_mut(1).unwrap().root else { panic!("a split") };
        let Node::Split { ratio, .. } = &mut **a else { panic!("a split") };
        *ratio = 0.7;
    });
    win.frames(SETTLE);
    assert!(win.app.session.pending.is_empty());
    let tab = &win.app.tabs[1];
    assert_eq!(tab.root.len(), 2, "the terminal that failed is gone");
    assert!(matches!(tab.root, Node::Split { ratio, .. } if ratio == 0.7), "and the drag is kept");
    assert!(tab.root.contains(tab.focused), "focus moved to a pane that opened");
    let saved = win.app.snapshot_session().unwrap();
    assert!(saved.tabs.iter().flat_map(|t| t.root.leaves()).all(|p| p.kind == PaneKind::Explorer), "no bare terminal saved for it");
}

#[test]
fn a_tab_shown_by_an_action_is_built_before_it_is_drawn() {
    let (_guard, dir) = dir_of("session-action");
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(terminal_tabs(&dir, 3, 1)), DESKTOP);
    win.frames(1);
    assert_eq!(tab_built(&win.app, 2), (false, true));
    // Applied after the frame's restore step: the tab still opens in this same frame.
    win.app.pending.push(crate::app::actions::Action::NextTab);
    win.frame(Vec::new());
    assert_eq!(win.app.tabs.shown_tab(), Some(2));
    assert_eq!(tab_built(&win.app, 2), (true, false), "built before it was drawn");
}

#[test]
fn a_home_tab_still_restoring_keeps_the_window() {
    let (_guard, dir) = dir_of("session-home");
    let s = Session {
        tabs: vec![TabState { root: leaf(PaneKind::Terminal, &dir, None), focused: 0, zoomed: false }],
        active: 0,
        explorer: Some(TabState { root: leaf(PaneKind::Explorer, &dir, None), focused: 0, zoomed: false }),
        explorer_active: false,
    };
    let mut win = TestApp::restoring(crate::config::Config::default(), Some(s), DESKTOP);
    win.frames(1);
    let home = win.app.tabs.home().unwrap().root.panes();
    assert!(home.iter().all(|&id| win.app.panes.get(id).is_none()), "the Files tab waits");
    // The last terminal tab goes before the Files tab has opened: its pane keeps the window.
    win.pass(|app, ctx| {
        app.tabs.remove(0);
        assert!(!app.close_if_empty(ctx), "the window stays");
    });
    assert!(win.app.tabs.home_shown());
    assert!(home.iter().all(|&id| win.app.panes.get(id).is_some()), "with the Files tab opened");
}

#[test]
fn one_autosave_at_a_time() {
    let mut win = restored(one_shell(&std::env::temp_dir()));
    win.app.session.save_session = true;
    // A write that waits until it is let go, so the first autosave is still running.
    let (go, wait) = std::sync::mpsc::channel::<()>();
    win.app.session.dirty = true;
    win.app.autosave_with(move |_, _| {
        let _ = wait.recv();
        Ok(true)
    });
    assert!(win.app.session.autosave.running());
    win.app.mark_session_dirty();
    let before = win.app.session.snapshots.get();
    win.app.autosave_with(|_, _| panic!("a second autosave started while one runs"));
    assert_eq!(win.app.session.snapshots.get(), before, "no snapshot while one is written");
    assert!(win.app.session.dirty, "the change waits for the next poll");
    win.app.session.save_session = false;
    drop(go);
}
