//! Stale file listings are re-read only for the explorers on screen, and off the UI thread.

use std::time::{Duration, Instant};

use egui::Vec2;

use crate::app::tests::{TempDir, TestApp};
use crate::config::Config;
use crate::pane::PaneKind;

/// One frame in a window `width` wide and 800 tall.
fn run(s: &mut TestApp, width: f32) {
    s.screen = Vec2::new(width, 800.0);
    s.frame(Vec::new());
}

/// The names the Files tab's explorer lists.
fn names(app: &crate::app::App) -> Vec<String> {
    app.panes.explorers().next().unwrap().entries.iter().map(|e| e.name.clone()).collect()
}

/// A background poll, as if the interval had passed.
fn poll(app: &mut crate::app::App) {
    app.timers.last_proc_poll = Instant::now() - Duration::from_secs(60);
    app.poll_background();
}

#[test]
fn only_explorers_on_screen_are_reread() {
    let dir = TempDir::new("refresh");
    std::fs::write(dir.join("one.txt"), "1").unwrap();

    let mut s = TestApp::new(Config::default(), Vec2::new(400.0, 800.0));
    run(&mut s, 400.0);
    s.app.toggle_explorer(&s.ctx);
    let id = s.app.panes.ids(PaneKind::Explorer).next().unwrap();
    s.app.panes.explorer_mut(id).unwrap().navigate(dir.to_path_buf());
    assert_eq!(names(&s.app), ["one.txt"]);

    // Back on the terminal tab: files changing don't make the hidden explorer read its folder.
    s.app.toggle_explorer(&s.ctx);
    assert!(!s.app.home_active);
    std::fs::write(dir.join("two.txt"), "2").unwrap();
    crate::file_explorer::files_changed();
    poll(&mut s.app);
    std::thread::sleep(Duration::from_millis(100));
    poll(&mut s.app);
    assert_eq!(names(&s.app), ["one.txt"]);

    // Shown again, it is re-read: in the background, so not by the time the poll returns.
    s.app.toggle_explorer(&s.ctx);
    assert!(s.app.home_active);
    poll(&mut s.app);
    assert_eq!(names(&s.app), ["one.txt"]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while names(&s.app) != ["one.txt", "two.txt"] {
        assert!(Instant::now() < deadline, "the explorer on screen wasn't re-read");
        std::thread::sleep(Duration::from_millis(5));
        poll(&mut s.app);
    }
}
