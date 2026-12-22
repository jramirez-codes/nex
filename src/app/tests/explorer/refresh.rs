//! Stale file listings are re-read only for the explorers on screen, and off the UI thread.

use std::time::{Duration, Instant};

use egui::Vec2;

use crate::app::tests::{TempDir, TestApp};
use crate::config::Config;
use crate::pane::PaneKind;

/// The names the Files tab's explorer lists.
fn names(app: &crate::app::App) -> Vec<String> {
    app.panes.explorers().next().unwrap().entries.iter().map(|e| e.name.clone()).collect()
}

/// A background poll, as if the interval had passed.
fn poll(app: &mut crate::app::App, ctx: &egui::Context) {
    app.timers.last_proc_poll = Instant::now() - Duration::from_secs(60);
    app.poll_background(ctx);
}

#[test]
fn only_explorers_on_screen_are_reread() {
    let dir = TempDir::new("refresh");
    std::fs::write(dir.join("one.txt"), "1").unwrap();

    let mut s = TestApp::new(Config::default(), Vec2::new(400.0, 800.0));
    s.frames(1);
    s.app.toggle_explorer(&s.ctx);
    let id = s.app.panes.ids(PaneKind::Explorer).next().unwrap();
    s.app.panes.explorer_mut(id).unwrap().navigate(dir.to_path_buf());
    assert_eq!(names(&s.app), ["one.txt"]);

    // Back on the terminal tab: files changing don't make the hidden explorer read its folder.
    s.app.toggle_explorer(&s.ctx);
    assert!(!s.app.tabs.home_shown());
    std::fs::write(dir.join("two.txt"), "2").unwrap();
    crate::file_explorer::files_changed();
    poll(&mut s.app, &s.ctx);
    std::thread::sleep(Duration::from_millis(100));
    poll(&mut s.app, &s.ctx);
    assert_eq!(names(&s.app), ["one.txt"]);

    // Shown again, it is re-read: in the background, so not by the time the poll returns.
    s.app.toggle_explorer(&s.ctx);
    assert!(s.app.tabs.home_shown());
    poll(&mut s.app, &s.ctx);
    assert_eq!(names(&s.app), ["one.txt"]);
    let deadline = Instant::now() + Duration::from_secs(10);
    while names(&s.app) != ["one.txt", "two.txt"] {
        assert!(Instant::now() < deadline, "the explorer on screen wasn't re-read");
        std::thread::sleep(Duration::from_millis(5));
        poll(&mut s.app, &s.ctx);
    }
}

/// A folder with a live watch isn't re-read when the interval passes: the watch says when it
/// changes.
#[cfg(target_os = "linux")]
#[test]
fn watched_files_pane_is_not_reread_on_the_timer() {
    let dir = TempDir::new("watched");
    std::fs::write(dir.join("one.txt"), "1").unwrap();

    let mut s = TestApp::new(Config::default(), Vec2::new(400.0, 800.0));
    s.frames(1);
    s.app.toggle_explorer(&s.ctx);
    let id = s.app.panes.ids(PaneKind::Explorer).next().unwrap();
    s.app.panes.explorer_mut(id).unwrap().navigate(dir.to_path_buf());
    assert_eq!(names(&s.app), ["one.txt"]);

    let explorer = s.app.panes.explorer_mut(id).unwrap();
    if !explorer.watched() {
        // The user's inotify instances are used up (other programs): nothing to check.
        return;
    }
    // Every inotify event in the process (other tests' folders too) makes every explorer
    // re-read through `files_changed`, so what is checked is the timer's own say.
    explorer.age_last_read();
    assert!(!explorer.due_by_timer(), "a watched folder is due on the timer");
    poll(&mut s.app, &s.ctx);
}
