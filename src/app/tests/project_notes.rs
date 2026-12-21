//! Opening a project note from the Agents pane: a note pane beside it, focused; asking again
//! focuses the one open; a new note is made in the folder; the pane comes back with the session.

use std::time::{Duration, Instant};

use egui::Vec2;
use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::Axis;
use crate::session::PaneKind;

/// A window with an Agents pane focused, and a folder with one note.
fn window() -> (TestApp, TempDir, String, u64) {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    let shell = h.app.focused_pane().unwrap();
    h.app.split_agents(&h.ctx, shell, Axis::Horizontal);
    let agents = h.app.panes.ids(PaneKind::Agents).next().unwrap();
    let dir = TempDir::new("app-notes");
    let file = notes::create(dir.path(), "Plan", "first words\n", &Author::You, now_ms()).map(|n| n.file).unwrap_or_else(|_| "plan.md".into());
    (h, dir, file, agents)
}

fn ask(h: &mut TestApp, agents: u64, request: crate::agents::Request) {
    h.app.pane_requests.push((agents, PaneRequest::Agents(request)));
    h.frames(2);
}

#[test]
fn opening_a_note_splits_a_note_pane_beside_the_agents_pane() {
    let (mut h, dir, file, agents) = window();
    let open = || crate::agents::Request::OpenNote { dir: dir.path().to_path_buf(), file: file.clone() };
    ask(&mut h, agents, open());
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.focused_pane(), Some(id));
    assert_eq!(h.app.panes.note(id).unwrap().origin, Some(agents));
    let tab = h.app.cur_tab().unwrap();
    assert!(tab.contains(agents) && tab.contains(id), "beside the Agents pane, in its tab");
    assert_eq!(h.app.shown_note(), Some((dir.path().to_path_buf(), file.clone())));

    // Asking again focuses the pane instead of opening another.
    h.app.focus_pane(agents);
    assert_eq!(h.app.focused_pane(), Some(agents));
    ask(&mut h, agents, open());
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1);
    assert_eq!(h.app.focused_pane(), Some(id));

    // The window's session has the note leaf.
    let s = h.app.snapshot_session().unwrap();
    let notes: Vec<_> = s.tabs.iter().flat_map(|t| t.root.leaves()).filter(|p| p.kind == PaneKind::Note).collect();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].note.as_deref(), Some(file.as_str()));
    assert_eq!(notes[0].cwd.as_deref(), Some(dir.path()));
}

#[test]
fn a_new_note_is_made_in_the_folder_and_opened() {
    let (mut h, dir, _, agents) = window();
    ask(&mut h, agents, crate::agents::Request::NewNote { dir: dir.path().to_path_buf() });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.focused_pane(), Some(id));
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(id).unwrap().file().is_empty() && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.app.panes.note(id).unwrap().file(), "untitled.md");
    assert!(notes::notes_dir(dir.path()).join("untitled.md").exists());
    assert_eq!(h.app.project_notes.notes(dir.path()).len(), 1, "the library has it at once");
}
