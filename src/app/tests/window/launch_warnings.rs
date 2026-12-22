//! A config with mistakes in it says so in a toast when the window opens, on the workspace
//! and on the connect screen alike.

use egui::Vec2;

use crate::app::tests::{DESKTOP, STEP, TestApp};
use crate::config::Config;

#[test]
fn config_warnings_show_as_a_toast_at_launch() {
    let mut s = TestApp::new(Config::default(), DESKTOP);
    s.frames(1);
    assert!(s.app.chrome.toast.is_none(), "a clean config shows nothing");
    let cfg = Config::parse("copy-on-select = flase\n", "config");
    assert_eq!(cfg.warnings, ["config:1: invalid copy-on-select `flase` (true, false or clipboard)"]);
    let mut s = TestApp::new(cfg, DESKTOP);
    // A slow start: the first frame comes 30 s after egui's clock started. The toast's own
    // clock starts there, so it's still up near the end of its time on screen.
    let mut input = s.input(Vec::new());
    input.time = Some(30.0);
    s.frame_with(input);
    assert!(s.app.chrome.toast.is_some());
    s.frames((4.5 / STEP) as usize);
    assert!(s.app.chrome.toast.is_some(), "the toast's time starts at the first frame");
    s.frames((1.0 / STEP) as usize);
    assert!(s.app.chrome.toast.is_none(), "and it goes after its time");
}

#[test]
fn config_warnings_show_on_the_connect_screen() {
    // A thin client (Android, `--remote`) shows the connect screen, not the workspace, first.
    let mut s = TestApp::new(Config::parse("glass = maybe\n", "config"), Vec2::new(420.0, 800.0));
    s.app.connect.active = true;
    s.frames(10);
    assert!(s.app.tabs.is_empty(), "still on the connect screen");
    assert!(s.app.chrome.toast.is_some(), "the warning is up");
    // Painted there: it runs its course and goes, as on the workspace.
    s.frames((6.0 / STEP) as usize);
    assert!(s.app.tabs.is_empty());
    assert!(s.app.chrome.toast.is_none(), "the toast was painted and expired");
}
