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
use crate::project_notes::Folder;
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
    let open = || crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file: file.clone() };
    ask(&mut h, agents, open());
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.focused_pane(), Some(id));
    assert_eq!(h.app.panes.note(id).unwrap().origin, Some(agents));
    let tab = h.app.cur_tab().unwrap();
    assert!(tab.contains(agents) && tab.contains(id), "beside the Agents pane, in its tab");
    assert_eq!(h.app.shown_note(), Some((Folder::local(dir.path().to_path_buf()), file.clone())));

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
    ask(&mut h, agents, crate::agents::Request::NewNote { folder: Folder::local(dir.path().to_path_buf()) });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.focused_pane(), Some(id));
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(id).unwrap().file().is_empty() && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.app.panes.note(id).unwrap().file(), "untitled.md");
    assert!(notes::notes_dir(dir.path()).join("untitled.md").exists());
    assert_eq!(h.app.project_notes.notes(&Folder::local(dir.path().to_path_buf())).unwrap_or_default().len(), 1, "the library has it at once");
}

fn key(h: &mut TestApp, key: egui::Key, modifiers: egui::Modifiers) {
    h.frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
}

/// A window with a note pane focused and `text` typed into it.
fn typed_note(text: &str) -> (TestApp, TempDir, u64) {
    let (mut h, dir, file, agents) = window();
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.focused_pane(), Some(id));
    // Typing before the note is read would be overwritten by it.
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(id).unwrap().text().is_empty() && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    h.app.panes.note_mut(id).unwrap().insert_text(text);
    (h, dir, id)
}

#[test]
fn the_editor_takes_its_selection_keys_before_the_app_does() {
    use egui::{Key, Modifiers};
    let (mut h, _dir, id) = typed_note("hello world");
    let selected = |h: &TestApp| h.app.panes.note(id).unwrap().copy();
    key(&mut h, Key::Home, Modifiers::NONE);
    key(&mut h, Key::End, Modifiers::SHIFT);
    assert!(selected(&h).is_some_and(|t| t.starts_with("hello world")), "Shift+End");

    key(&mut h, Key::End, Modifiers::NONE);
    key(&mut h, Key::ArrowLeft, Modifiers::CTRL | Modifiers::SHIFT);
    let word = selected(&h).expect("Ctrl+Shift+Left selects");
    assert!(!word.is_empty(), "{word:?}");
}

#[test]
fn an_app_shortcut_the_editor_doesnt_use_still_runs() {
    use egui::{Key, Modifiers};
    let (mut h, _dir, id) = typed_note("hello");
    let before = h.app.panes.ids(PaneKind::Agents).count();
    key(&mut h, Key::A, Modifiers::CTRL | Modifiers::SHIFT);
    h.frames(2);
    assert_ne!(h.app.panes.ids(PaneKind::Agents).count(), before, "Ctrl+Shift+A toggled the Agents pane");
    assert!(h.app.panes.note(id).unwrap().text().contains("hello"));
}

#[test]
fn an_ime_commit_types_into_the_note() {
    let (mut h, _dir, id) = typed_note("");
    h.frame(vec![egui::Event::Ime(egui::ImeEvent::Commit("hi".into()))]);
    assert!(h.app.panes.note(id).unwrap().text().contains("hi"));
}
