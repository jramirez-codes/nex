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
    // The word key: Ctrl on Linux and Windows, Option on macOS.
    let word_key = match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => Modifiers::CTRL,
        crate::platform::ShortcutStyle::Cmd => Modifiers::ALT,
    };
    key(&mut h, Key::ArrowLeft, word_key | Modifiers::SHIFT);
    let word = selected(&h).expect("Ctrl+Shift+Left (Option+Shift+Left on macOS) selects");
    assert!(!word.is_empty(), "{word:?}");
}

#[test]
fn an_app_shortcut_the_editor_doesnt_use_still_runs() {
    use egui::{Key, Modifiers};
    let (mut h, _dir, id) = typed_note("hello");
    let before = h.app.panes.ids(PaneKind::Agents).count();
    // The Agents toggle: Ctrl+Shift+A, Cmd+Shift+A on macOS.
    let app_key = match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => Modifiers::CTRL,
        crate::platform::ShortcutStyle::Cmd => Modifiers::MAC_CMD | Modifiers::COMMAND,
    };
    key(&mut h, Key::A, app_key | Modifiers::SHIFT);
    h.frames(2);
    assert_ne!(h.app.panes.ids(PaneKind::Agents).count(), before, "Ctrl+Shift+A toggled the Agents pane");
    assert!(h.app.panes.note(id).unwrap().text().contains("hello"));
}

#[test]
fn quitting_closes_the_note_panes_and_their_text_is_written() {
    let (mut h, dir, id) = typed_note("on quit ");
    let file = h.app.panes.note(id).unwrap().file().to_string();
    h.app.finish_notes_on_exit();
    assert!(!h.app.panes.has(PaneKind::Note));
    let text = notes::read(dir.path(), &file).expect("the note");
    assert!(text.contains("on quit "), "{text:?}");
}

#[test]
fn an_ime_commit_types_into_the_note() {
    let (mut h, _dir, id) = typed_note("");
    h.frame(vec![egui::Event::Ime(egui::ImeEvent::Commit("hi".into()))]);
    assert!(h.app.panes.note(id).unwrap().text().contains("hi"));
}

#[test]
fn a_remote_note_pane_is_saved_with_its_host() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    let (mut h, _dir, _file, agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = || Folder::remote(Host { target: target.clone(), direct: None }, std::path::PathBuf::from("/home/user/project"));
    let open = || crate::agents::Request::OpenNote { folder: folder(), file: "plan.md".into() };
    ask(&mut h, agents, open());
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert!(h.app.pane_cwd(id).is_none(), "no folder on this machine");

    let s = h.app.snapshot_session().unwrap();
    let leaves: Vec<_> = s.tabs.iter().flat_map(|t| t.root.leaves()).filter(|p| p.kind == PaneKind::Note).collect();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0].cwd.as_deref(), Some(std::path::Path::new("/home/user/project")));
    assert_eq!(leaves[0].note.as_deref(), Some("plan.md"));
    assert_eq!(leaves[0].note_host.as_ref(), Some(&target));

    // The same folder on the same host is the same pane.
    h.app.focus_pane(agents);
    ask(&mut h, agents, open());
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1);
    assert_eq!(h.app.focused_pane(), Some(id));
}

#[test]
fn remote_agents_folders_are_watched() {
    use crate::agents::model::{AgentKey, AgentKind, Probe, Source, Status, remote_key};
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    h.frames(1);
    h.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let host = || Host { target: target.clone(), direct: None };
    let now = Instant::now();
    let probe = |pane: AgentKey, source: Source, cwd: &str| Probe {
        pane,
        tab: None,
        kind: AgentKind::CLAUDE,
        title: "Fix the tests".into(),
        mark: None,
        cwd: Some(cwd.into()),
        session_name: None,
        session_status: Some("idle".into()),
        attention: false,
        last_output: now,
        last_input: now,
        source,
        reported: Some(Status::Working),
        team: Default::default(),
    };
    let remote =
        Source::Remote { host: "example-host.invalid".into(), target: target.clone(), session: "3fa91c0e".into(), pane: None, asleep: false };
    h.app.agents.tracker.update(vec![probe(remote_key("example-host.invalid", "3fa91c0e"), remote, "/home/user/project")], Instant::now());

    // A folder with a listing: kept while an agent works there, dropped when none does.
    let watched = Folder::remote(host(), std::path::PathBuf::from("/home/user/project"));
    let other = Folder::remote(host(), std::path::PathBuf::from("/home/user/other"));
    h.app.project_notes.set(watched.clone(), Vec::new());
    h.app.project_notes.set(other.clone(), Vec::new());
    // The watch runs on a process poll, which this test holds off: run it by hand.
    h.app.watch_project_notes(&h.ctx);
    assert!(h.app.project_notes.notes(&watched).is_some(), "the remote agent's folder is watched");
    assert!(h.app.project_notes.notes(&other).is_none(), "another folder on the host isn't");
}
