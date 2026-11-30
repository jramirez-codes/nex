//! Ctrl+G opens a Changes pane beside the focused pane and closes it again; it is drawn
//! (wide and narrow) without trouble, and comes back with the session.

use std::process::Command;
use std::time::{Duration, Instant};

use egui::Vec2;

use crate::app::actions::Action;
use crate::app::tests::{TempDir, TestApp};
use crate::config::Config;
use crate::session::PaneKind;

/// A repository with a modified, a staged and an untracked file, or `None` without git.
fn repo() -> Option<TempDir> {
    let dir = TempDir::new("app-diff");
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(dir.path())
            .args(["-c", "user.name=nex", "-c", "user.email=nex@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
    };
    git(&["init", "-q"]).ok().filter(|o| o.status.success())?;
    std::fs::write(dir.join("main.rs"), "fn main() {\n    let x = 1;\n}\n").unwrap();
    git(&["add", "."]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    std::fs::write(dir.join("main.rs"), "fn main() {\n    let x = 2;\n    println!(\"{x}\");\n}\n").unwrap();
    std::fs::write(dir.join("lib.rs"), "pub fn f() {}\n").unwrap();
    git(&["add", "lib.rs"]).unwrap();
    std::fs::write(dir.join("notes.md"), "# notes\n").unwrap();
    Some(dir)
}

/// One frame in a window `width` wide and 800 tall.
fn run(h: &mut TestApp, width: f32) {
    h.screen = Vec2::new(width, 800.0);
    h.frame(Vec::new());
}

#[test]
fn ctrl_g_toggles_a_changes_pane_that_draws_and_restores() {
    let Some(dir) = repo() else { return };
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    run(&mut h, 1400.0);
    let shell = h.app.focused_pane().unwrap();
    h.app.split_diff(&h.ctx, shell, crate::pane::Axis::Horizontal);
    let id = h.app.panes.ids(PaneKind::Diff).next().unwrap();
    assert_eq!(h.app.focused_pane(), Some(id));
    // Point it at the repository (the shell's own cwd is wherever the tests run).
    h.app.panes.diff_mut(id).unwrap().follow(None, dir.to_path_buf());

    // Draw until git has answered, wide (list beside diff) and narrow (one at a time).
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.diff(id).unwrap().loading() && Instant::now() < deadline {
        run(&mut h, 1400.0);
        std::thread::sleep(Duration::from_millis(10));
    }
    for width in [1400.0, 700.0, 500.0] {
        for _ in 0..3 {
            run(&mut h, width);
        }
    }
    assert!(h.app.pane_label(id).0.ends_with("Changes"), "{}", h.app.pane_label(id).0);
    let d = h.app.panes.diff_mut(id).unwrap();
    assert_eq!(d.copy_text().as_deref(), Some("lib.rs"), "the staged file comes first");
    assert!(d.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    for _ in 0..3 {
        run(&mut h, 1400.0);
    }

    let s = h.app.snapshot_session().unwrap();
    let kinds: Vec<PaneKind> = s.tabs[0].root.leaves().iter().map(|p| p.kind).collect();
    assert_eq!(kinds, vec![PaneKind::Terminal, PaneKind::Diff]);

    // Ctrl+G again closes it, and focus goes back to the shell.
    h.app.pending.push(Action::ToggleGitDiff);
    run(&mut h, 1400.0);
    assert!(!h.app.panes.has(PaneKind::Diff));
    assert_eq!(h.app.focused_pane(), Some(shell));
    // And once more opens it.
    h.app.pending.push(Action::ToggleGitDiff);
    run(&mut h, 1400.0);
    assert_eq!(h.app.panes.ids(PaneKind::Diff).count(), 1);
}

/// Zooming a Changes pane goes through `set_pane_font`: clamped to the font limits, with no
/// entry of its own at the config size, and cell metrics ready for the size it lands on.
#[test]
fn a_changes_pane_zooms_within_the_font_limits() {
    use crate::config::{FONT_MAX, FONT_MIN};
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    run(&mut h, 1400.0);
    let shell = h.app.focused_pane().unwrap();
    h.app.split_diff(&h.ctx, shell, crate::pane::Axis::Horizontal);
    let id = h.app.focused_pane().unwrap();
    assert!(h.app.panes.diff(id).is_some());
    let base = h.app.cfg.font_size;

    h.app.apply(&h.ctx, Action::FontBigger);
    assert_eq!(h.app.pane_font(id), base + 1.0);
    assert!(h.app.metrics.contains_key(&(base + 1.0).to_bits()));
    assert_eq!(h.app.pane_font(shell), base, "only the Changes pane zooms");
    h.app.apply(&h.ctx, Action::FontSmaller);
    assert_eq!(h.app.pane_font(id), base);
    assert!(!h.app.pane_fonts.contains_key(&id), "back at the config size, it follows the config again");
    for _ in 0..200 {
        h.app.apply(&h.ctx, Action::FontBigger);
    }
    assert_eq!(h.app.pane_font(id), FONT_MAX);
    for _ in 0..200 {
        h.app.apply(&h.ctx, Action::FontSmaller);
    }
    assert_eq!(h.app.pane_font(id), FONT_MIN);
    h.app.apply(&h.ctx, Action::FontReset);
    assert_eq!(h.app.pane_font(id), base);
    assert!(!h.app.pane_fonts.contains_key(&id));
}
