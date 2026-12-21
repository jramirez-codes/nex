//! Opening a project note from the Agents pane: a note pane in a tab of its own, focused; asking
//! again shows and focuses the one open (under any name its file had); a new note is made in
//! the folder; the pane comes back with the session.

use std::time::{Duration, Instant};

use egui::Vec2;
use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::Axis;
use crate::project_notes::Folder;
use crate::project_notes::store::Identity;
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
fn opening_a_note_opens_it_in_a_new_tab() {
    let (mut h, dir, file, agents) = window();
    let open = || crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file: file.clone() };
    let tabs = h.app.tabs.len();
    ask(&mut h, agents, open());
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.focused_pane(), Some(id));
    assert_eq!(h.app.panes.note(id).unwrap().origin, Some(agents));
    assert_eq!(h.app.tabs.len(), tabs + 1, "a tab of its own");
    let tab = h.app.cur_tab().unwrap();
    assert_eq!(tab.root.panes(), vec![id], "the shown tab holds only the note");
    assert!(!tab.contains(agents));
    let agents_tab = h.app.tabs.iter().find(|t| t.contains(agents)).expect("the Agents pane's tab");
    assert!(!agents_tab.contains(id));
    assert_eq!(h.app.shown_note(), Some((Folder::local(dir.path().to_path_buf()), file.clone())));

    // Asking again focuses the pane instead of opening another.
    h.app.focus_pane(agents);
    assert_eq!(h.app.focused_pane(), Some(agents));
    ask(&mut h, agents, open());
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1);
    assert_eq!(h.app.tabs.len(), tabs + 1);
    assert!(h.app.cur_tab().unwrap().contains(id));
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

#[test]
fn opening_an_open_note_shows_its_tab_and_focuses_it() {
    let (mut h, dir, file, agents) = window();
    let open = || crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file: file.clone() };
    ask(&mut h, agents, open());
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    let note_tab = h.app.cur_tab().unwrap().uid;
    h.app.focus_pane(agents);
    h.pass(|app, ctx| app.new_tab(ctx, None, None));
    h.frames(2);
    // A terminal split off the note pane, zoomed.
    h.app.focus_pane(id);
    h.pass(|app, ctx| app.split(ctx, id, Axis::Vertical));
    h.frames(2);
    assert_eq!(h.app.cur_tab().unwrap().uid, note_tab);
    assert_ne!(h.app.focused_pane(), Some(id), "the new terminal has focus");
    h.act(crate::app::Action::ToggleZoom);
    assert!(h.app.cur_tab().unwrap().zoomed);
    h.app.focus_pane(agents);
    assert_ne!(h.app.cur_tab().unwrap().uid, note_tab);
    let tabs = h.app.tabs.len();

    ask(&mut h, agents, open());
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1);
    assert_eq!(h.app.tabs.len(), tabs);
    assert_eq!(h.app.cur_tab().unwrap().uid, note_tab);
    assert_eq!(h.app.focused_pane(), Some(id));
    assert!(!h.app.cur_tab().unwrap().zoomed);
}

#[test]
fn a_note_from_the_agents_tab_opens_in_a_tab_it_can_leave() {
    let (mut h, dir, file, first) = window();
    h.app.focus_pane(first);
    h.app.toggle_agents_tab();
    h.frames(2);
    assert!(h.app.tabs.home_shown());
    let agents = h.app.focused_pane().expect("the home tab's Agents pane");
    assert!(h.app.panes.agents(agents).is_some());
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert!(h.app.tabs.iter().any(|t| t.contains(id)), "a terminal tab holds it");
    assert!(!h.app.tabs.home().unwrap().contains(id), "not the home tab");
    let other = h.app.tabs.iter().find(|t| !t.contains(id)).expect("another terminal tab").uid;
    let own = h.app.tabs.iter().find(|t| t.contains(id)).unwrap().uid;
    h.act(crate::app::Action::PaneToTab(id, other));
    assert!(h.app.tabs.iter().find(|t| t.uid == other).unwrap().contains(id));
    assert!(h.app.tabs.iter().all(|t| t.uid != own), "its own tab is gone");
}

#[test]
fn a_renamed_note_is_still_found_by_its_old_name() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let open = |file: String| crate::agents::Request::OpenNote { folder: folder.clone(), file };
    ask(&mut h, agents, open(file.clone()));
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(id).unwrap().text().is_empty() && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => key(&mut h, egui::Key::Home, egui::Modifiers::CTRL),
        crate::platform::ShortcutStyle::Cmd => key(&mut h, egui::Key::ArrowUp, egui::Modifiers::MAC_CMD),
    }
    h.app.panes.note_mut(id).unwrap().insert_text("# Renamed plan\n");
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.app.panes.note(id).unwrap().file() == file && Instant::now() < deadline {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    let new = h.app.panes.note(id).unwrap().file().to_string();
    assert_ne!(new, file, "the note was renamed by its title");
    for name in [file.clone(), new] {
        h.app.focus_pane(agents);
        ask(&mut h, agents, open(name));
        assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 1);
        assert_eq!(h.app.focused_pane(), Some(id));
    }
}

#[test]
fn a_new_note_opens_in_a_new_tab() {
    let (mut h, dir, _, agents) = window();
    let tabs = h.app.tabs.len();
    ask(&mut h, agents, crate::agents::Request::NewNote { folder: Folder::local(dir.path().to_path_buf()) });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    assert_eq!(h.app.tabs.len(), tabs + 1);
    assert_eq!(h.app.cur_tab().unwrap().root.panes(), vec![id]);
    assert_eq!(h.app.focused_pane(), Some(id));
}

/// Frames (10 ms apart) until `done`, for up to 10 s; panics with `what` if it never is.
fn until(h: &mut TestApp, what: &str, done: impl Fn(&TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(h) {
        assert!(Instant::now() < deadline, "never: {what}");
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// New note (`untitled.md`) retitled `Plan` (renamed `plan.md`, `untitled.md` a former name),
/// then a second New note, which nex-host names `untitled.md` again:
/// `(window, folder, Agents pane, the Plan pane, the second pane)`.
fn a_new_note_after_a_renamed_one() -> (TestApp, TempDir, u64, u64, u64) {
    let (mut h, dir, _, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    ask(&mut h, agents, crate::agents::Request::NewNote { folder: folder.clone() });
    let plan = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    until(&mut h, "the first note is made", |h| h.app.panes.note(plan).unwrap().file() == "untitled.md");
    match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => key(&mut h, egui::Key::Home, egui::Modifiers::CTRL),
        crate::platform::ShortcutStyle::Cmd => key(&mut h, egui::Key::ArrowUp, egui::Modifiers::MAC_CMD),
    }
    h.app.panes.note_mut(plan).unwrap().insert_text("# Plan\n");
    until(&mut h, "the note is renamed by its title", |h| {
        let n = h.app.panes.note(plan).unwrap();
        n.file() != "untitled.md" && !n.unsaved()
    });
    let renamed = h.app.panes.note(plan).unwrap().file().to_string();

    h.app.focus_pane(agents);
    ask(&mut h, agents, crate::agents::Request::NewNote { folder: folder.clone() });
    let second = h.app.panes.ids(PaneKind::Note).find(|&id| id != plan).expect("a second note pane");
    until(&mut h, "the second note is made", |h| !h.app.panes.note(second).unwrap().file().is_empty());
    assert_eq!(h.app.panes.note(second).unwrap().file(), "untitled.md", "nex-host reuses the free name");
    assert_eq!(h.app.panes.note(plan).unwrap().file(), renamed);
    (h, dir, agents, plan, second)
}

#[test]
fn a_reused_name_opens_its_own_note_while_that_note_is_open() {
    let (mut h, dir, agents, plan, second) = a_new_note_after_a_renamed_one();
    h.app.focus_pane(agents);
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file: "untitled.md".into() });
    assert_eq!(h.app.focused_pane(), Some(second), "the pane whose file it is now, not the one it was");
    assert_ne!(h.app.focused_pane(), Some(plan));
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 2);
}

#[test]
fn a_reused_name_opens_its_own_note_after_that_note_was_closed() {
    let (mut h, dir, agents, plan, second) = a_new_note_after_a_renamed_one();
    h.act(crate::app::Action::ClosePane(second));
    assert!(h.app.panes.note(second).is_none());
    assert!(notes::notes_dir(dir.path()).join("untitled.md").exists());
    h.app.focus_pane(agents);
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file: "untitled.md".into() });
    let opened = h.app.focused_pane().unwrap();
    assert_ne!(opened, plan, "the Plan pane only was untitled.md");
    assert_eq!(h.app.panes.note(opened).map(|n| n.file()), Some("untitled.md"));
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 2);
}

/// `Delete` on the note row of `file` in `folder`, as the Agents pane asks it.
fn ask_delete(h: &mut TestApp, agents: u64, folder: Folder, file: &str) {
    let identity = if folder.is_local() { identity(&folder.dir, file) } else { Identity::of(&remote_note(file)) };
    ask(h, agents, crate::agents::Request::DeleteNote { folder, file: file.into(), title: "Plan".into(), identity });
}

/// Which note `file` of the folder at `dir` is now, as its row would carry it.
fn identity(dir: &std::path::Path, file: &str) -> Identity {
    Identity::of(notes::list(dir).unwrap().iter().find(|n| n.file == file).expect("the note"))
}

/// A note as a host lists it.
fn remote_note(file: &str) -> notes::Note {
    notes::Note {
        file: file.into(),
        title: "Plan".into(),
        started_at: 5,
        started_by: Some(Author::You),
        edited_by: None,
        edited_at: 6,
        checked: 0,
        boxes: 0,
    }
}

/// The line a host answers a listing of `dir` with.
#[cfg(target_os = "linux")]
fn listing(dir: &str, listed: Vec<notes::Note>) -> String {
    let folders = Some(vec![nex_host::proto::NoteFolder { dir: dir.into(), notes: listed, error: None }]);
    let response = nex_host::proto::Response { ok: true, folders, ..Default::default() };
    format!("{}\n", serde_json::to_string(&response).unwrap())
}

/// The files of the folder's notes folder that are notes.
fn note_files(dir: &TempDir) -> Vec<String> {
    let found = std::fs::read_dir(notes::notes_dir(dir.path())).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect());
    let mut files: Vec<String> = found.unwrap_or_default();
    files.retain(|f| f.ends_with(".md"));
    files
}

/// A window with the note open and text typed into it that isn't saved yet.
fn open_with_unsaved_typing() -> (TestApp, TempDir, String, u64, u64) {
    let (mut h, dir, file, agents) = window();
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file: file.clone() });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    h.app.panes.note_mut(id).unwrap().insert_text("typed just before the delete");
    (h, dir, file, agents, id)
}

#[test]
fn delete_asks_first_and_cancel_deletes_nothing() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    let folder = Folder::local(dir.path().to_path_buf());
    ask_delete(&mut h, agents, folder.clone(), &file);
    assert!(
        matches!(&h.app.ssh.agent_prompt, Some(crate::app::ssh::hosts::AgentPrompt::DeleteNote { file: f, .. }) if *f == file),
        "{:?}",
        h.app.ssh.agent_prompt
    );
    assert!(h.app.ssh_modal_open(), "the alert takes the keyboard");
    assert!(notes::notes_dir(dir.path()).join(&file).exists(), "nothing is deleted before the answer");
    key(&mut h, egui::Key::Escape, egui::Modifiers::NONE);
    h.frames(3);
    assert!(h.app.ssh.agent_prompt.is_none());
    assert!(notes::notes_dir(dir.path()).join(&file).exists());
    assert!(h.app.panes.note(id).is_some(), "its pane stays");
}

#[test]
fn a_confirmed_delete_removes_the_note_closes_its_pane_and_writes_nothing_back() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    let folder = Folder::local(dir.path().to_path_buf());
    ask_delete(&mut h, agents, folder.clone(), &file);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.app.panes.note(id).is_none(), "its pane is closed at once");
    until(&mut h, "the file is gone", |_| !notes::notes_dir(dir.path()).join(&file).exists());
    // Give a write-back every chance to happen.
    for _ in 0..30 {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(note_files(&dir).is_empty(), "no note, no copy: {:?}", note_files(&dir));
    assert!(notes::list(dir.path()).unwrap().is_empty(), "its index entry is gone too");
    assert!(h.app.chrome.toast.is_none(), "nothing failed");
}

#[test]
fn a_note_that_cant_be_found_is_said_so_and_its_unsaved_text_kept() {
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let which = identity(dir.path(), &file);
    // Its file is gone already: a pane that wrote its text back would make a note of it.
    notes::delete(dir.path(), &file).unwrap();
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, Folder::local(dir.path().to_path_buf()), file, which);
    assert!(h.app.panes.note(id).is_none());
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("renamed or is already gone")));
    settle_jobs(&mut h);
    assert!(note_files(&dir).is_empty(), "the pane wrote nothing back: {:?}", note_files(&dir));
    let kept = copies();
    assert_eq!(kept.len(), 1, "{kept:?}");
    let said = h.app.chrome.toast.as_ref().unwrap().text().to_string();
    assert!(said.contains(&kept[0].display().to_string()), "{said}");
    let _ = std::fs::remove_file(&kept[0]);
}

#[test]
fn a_note_someone_else_retitled_is_deleted_under_its_new_name() {
    let (mut h, dir, file, _agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
    let base = notes::read(dir.path(), &file).unwrap();
    let which = identity(dir.path(), &file);
    let agent = Author::Agent { name: "builder".into(), cli: None };
    notes::save_over(dir.path(), &file, &base, "# Better plan\n", &agent, now_ms()).unwrap();
    // Listed again while the alert is up: the old name is no longer there.
    h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
    assert!(!note_files(&dir).contains(&file), "renamed");
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, file, which);
    until(&mut h, "the renamed note is deleted", |_| note_files(&dir).is_empty());
    settle_jobs(&mut h);
    assert!(h.app.chrome.toast.is_none(), "nothing failed");
}

/// Closing the window right after confirming (the delete can close the last tab itself)
/// still deletes: quit waits for it.
#[test]
#[cfg(target_os = "linux")]
fn quitting_waits_for_a_delete_under_way() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    let (log, answer) = fake_ssh("quit-delete");
    let slow = FAKE_SSH.replace("#!/bin/sh\n", "#!/bin/sh\nsleep 1\n");
    std::fs::write(log.parent().unwrap().join("bin").join("ssh"), slow).unwrap();
    let ok = serde_json::to_string(&nex_host::proto::Response::ok()).unwrap();
    std::fs::write(&answer, format!("{ok}\n")).unwrap();
    std::fs::write(log.parent().unwrap().join("list"), listing("/home/user/project", vec![remote_note("plan.md")])).unwrap();
    let (mut h, _dir, _file, _agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, "plan.md".into(), Identity::of(&remote_note("plan.md")));
    h.app.finish_notes_on_exit();
    assert!(std::fs::read_to_string(&log).is_ok_and(|s| s.contains("note_delete")), "the delete was done before quit returned");
}

/// Where closing and doomed panes keep copies under test.
fn copies() -> Vec<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("nex-note-pane-state-{}", std::process::id())).join("unsaved-notes");
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Frames for a moment: what a job still running would do has happened.
fn settle_jobs(h: &mut TestApp) {
    for _ in 0..30 {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Replaces the focused note's text with one under another title, which a save renames the
/// file for.
fn retitle(h: &mut TestApp, id: u64) {
    let pane = h.app.panes.note_mut(id).unwrap();
    pane.select_all();
    pane.insert_text("# Renamed\ntyped just before the delete\n");
}

#[test]
fn a_save_that_renamed_the_note_before_the_delete_doesnt_keep_it_alive() {
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let which = identity(dir.path(), &file);
    retitle(&mut h, id);
    // The save of the retitling text starts and writes, its result not yet taken.
    h.frames(1);
    std::thread::sleep(Duration::from_millis(700));
    h.frames(1);
    until_saved_elsewhere(&dir, &file);
    assert_eq!(h.app.panes.note(id).unwrap().file(), file, "the pane hasn't heard of the new name");
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, Folder::local(dir.path().to_path_buf()), file, which);
    until(&mut h, "the renamed note is deleted", |_| note_files(&dir).is_empty());
    settle_jobs(&mut h);
    assert!(note_files(&dir).is_empty(), "{:?}", note_files(&dir));
    assert!(copies().is_empty(), "the copy goes once it's deleted: {:?}", copies());
}

/// Waits, without a frame, until `file` has been renamed.
fn until_saved_elsewhere(dir: &TempDir, file: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while notes::notes_dir(dir.path()).join(file).exists() {
        assert!(Instant::now() < deadline, "the save never renamed {file}: {:?}", note_files(dir));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_note_renamed_while_the_alert_is_up_is_still_deleted() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    retitle(&mut h, id);
    ask_delete(&mut h, agents, Folder::local(dir.path().to_path_buf()), &file);
    until(&mut h, "the save renames the note", |h| h.app.panes.note(id).is_some_and(|p| p.file() != file && !p.unsaved()));
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.app.panes.note(id).is_none(), "its pane is closed");
    until(&mut h, "the renamed note is deleted", |_| note_files(&dir).is_empty());
}

#[test]
#[cfg(unix)]
fn a_failed_delete_keeps_the_unsaved_text_and_says_where() {
    use std::os::unix::fs::PermissionsExt;
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let notes_dir = notes::notes_dir(dir.path());
    let mode = |m| std::fs::set_permissions(&notes_dir, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, Folder::local(dir.path().to_path_buf()), file.clone(), identity(dir.path(), &file));
    assert!(h.app.panes.note(id).is_none());
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().starts_with("Couldn't delete the note")));
    mode(0o755);
    let kept = copies();
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert!(std::fs::read_to_string(&kept[0]).unwrap().contains("typed just before the delete"));
    let said = h.app.chrome.toast.as_ref().unwrap().text().to_string();
    assert!(said.contains(&kept[0].display().to_string()), "{said}");
    assert!(notes_dir.join(&file).exists(), "the note is still there");
    let _ = std::fs::remove_file(&kept[0]);
}

#[test]
fn a_delete_takes_the_note_out_of_the_list_in_the_same_frame() {
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let folder = Folder::local(dir.path().to_path_buf());
    h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
    assert!(h.app.project_notes.notes(&folder).unwrap().iter().any(|n| n.file == file));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder.clone(), file.clone(), identity(dir.path(), &file));
    assert!(h.app.project_notes.notes(&folder).unwrap().iter().all(|n| n.file != file), "gone from the Notes group at once");
    assert!(h.app.panes.note(id).is_none());
}

/// The note asked for was retitled while the alert was up, and another took its old file
/// name: the one asked for is deleted, and the new one, open in a pane, is left alone.
#[test]
fn a_new_note_that_took_the_old_name_is_not_deleted() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let which = identity(dir.path(), &file);
    let base = notes::read(dir.path(), &file).unwrap();
    notes::save_over(dir.path(), &file, &base, "# Better plan\n", &Author::You, now_ms()).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    let new = notes::create(dir.path(), "Plan", "another\n", &Author::You, now_ms()).unwrap();
    assert_eq!(new.file, file, "the new note has the old name");
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: folder.clone(), file: file.clone() });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    until(&mut h, "the new note's text", |h| h.app.panes.note(id).unwrap().text().contains("another"));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, file.clone(), which);
    until(&mut h, "the old note is deleted", |_| note_files(&dir) == [file.clone()]);
    settle_jobs(&mut h);
    assert!(h.app.panes.note(id).is_some(), "the new note's pane stays");
    assert!(notes::read(dir.path(), &file).unwrap().contains("another"));
}

/// Hold `dir`'s notes lock, as a writer in the middle of a write does: a delete waits for it.
#[cfg(unix)]
fn hold_notes_lock(dir: &std::path::Path) -> std::fs::File {
    let path = notes::notes_dir(dir).join(".lock");
    let file = std::fs::File::options().write(true).create(true).truncate(false).open(path).unwrap();
    assert!(nex_host::sys::try_lock(&file));
    file
}

#[cfg(unix)]
fn listed(h: &TestApp, folder: &Folder) -> Vec<notes::Note> {
    h.app.project_notes.notes(folder).unwrap_or_default().to_vec()
}

/// While a delete waits, the folder is still listed: the note stays out of the list and can't
/// be opened, and another note that takes its name shows.
#[test]
#[cfg(unix)]
fn a_note_being_deleted_is_neither_listed_nor_opened() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let all = notes::list(dir.path()).unwrap();
    h.app.project_notes.set(folder.clone(), all.clone());
    let held = hold_notes_lock(dir.path());
    ask_delete(&mut h, agents, folder.clone(), &file);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);

    h.app.project_notes.set(folder.clone(), all.clone());
    assert!(listed(&h, &folder).is_empty(), "a listing doesn't bring it back");
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: folder.clone(), file: file.clone() });
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 0, "not opened");
    assert!(h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("being deleted")));

    let other = notes::Note { started_at: all[0].started_at + 1, ..all[0].clone() };
    h.app.project_notes.set(folder.clone(), vec![other.clone()]);
    assert_eq!(listed(&h, &folder), vec![other]);
    assert!(!h.app.project_notes.is_deleting(&folder, &file));

    drop(held);
    until(&mut h, "the delete", |_| note_files(&dir).is_empty());
}

/// A delete that fails puts the note's row back.
#[test]
#[cfg(unix)]
fn a_note_whose_delete_fails_is_listed_again() {
    use std::os::unix::fs::PermissionsExt;

    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let all = notes::list(dir.path()).unwrap();
    h.app.project_notes.set(folder.clone(), all.clone());
    let held = hold_notes_lock(dir.path());
    ask_delete(&mut h, agents, folder.clone(), &file);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(listed(&h, &folder).is_empty());
    let notes_dir = notes::notes_dir(dir.path());
    std::fs::set_permissions(&notes_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    drop(held);
    until(&mut h, "the failure", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("Couldn't delete")));
    let back = listed(&h, &folder);
    std::fs::set_permissions(&notes_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(back, all);
    assert!(!h.app.project_notes.is_deleting(&folder, &file));
}

/// A hand-written note (nothing records it) that changes while the alert is up: it isn't
/// deleted, the toast says why, and its tab closes so that nothing writes the old text back.
#[test]
fn an_unrecorded_note_that_changed_closes_its_tab_and_says_why_it_stays() {
    let (mut h, dir, _file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let path = notes::notes_dir(dir.path()).join("hand.md");
    std::fs::write(&path, "# Hand\nby hand\n").unwrap();
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(an_hour_ago).unwrap();
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: folder.clone(), file: "hand.md".into() });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    until(&mut h, "the note's text", |h| h.app.panes.note(id).unwrap().text().contains("by hand"));
    ask_delete(&mut h, agents, folder, "hand.md");
    std::fs::write(&path, "# Hand\nchanged outside\n").unwrap();
    until(&mut h, "the pane reads the change", |h| h.app.panes.note(id).unwrap().text().contains("changed outside"));
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.app.panes.note(id).is_none(), "its tab is closed");
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("changed since you asked")));
    settle_jobs(&mut h);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# Hand\nchanged outside\n");
}

/// On a host, the daemon is told which note: one nothing recorded that is gone is refused
/// there, and said so here.
#[test]
#[cfg(target_os = "linux")]
fn a_hosts_note_is_deleted_by_identity_and_a_gone_one_is_said_so() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    let (log, answer) = fake_ssh("gone");
    let gone = nex_host::proto::Response::error("no such note: a.md");
    std::fs::write(&answer, format!("{}\n", serde_json::to_string(&gone).unwrap())).unwrap();
    let (mut h, _dir, _file, _agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, "a.md".into(), Identity { started_at: 5, started_by: None });
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("renamed or is already gone")));
    let sent = std::fs::read_to_string(&log).unwrap();
    assert!(sent.contains(r#""identity":{"started_at":5}"#), "{sent}");
}

/// Records the request; a listing is answered with the line in `list` when there is one,
/// anything else with `answer`'s.
#[cfg(target_os = "linux")]
const FAKE_SSH: &str = "#!/bin/sh\nread -r line\necho \"$line\" >> \"$FAKE_LOG\"\ncase \"$line\" in *note_list*) [ -f \"$FAKE_LIST\" ] && exec cat \"$FAKE_LIST\";; esac\ncat \"$FAKE_ANSWER\"\n";

/// A stand-in `ssh` that records what it is sent and answers with the line in `answer`.
/// Changes `PATH` (every test of nextest runs in a process of its own).
#[cfg(target_os = "linux")]
fn fake_ssh(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let root = std::env::temp_dir().join(format!("nex-app-{name}-{}", std::process::id()));
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let (log, answer) = (root.join("log"), root.join("answer"));
    std::fs::write(bin.join("ssh"), FAKE_SSH).unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: the test's own process, before it starts anything that reads the environment.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("FAKE_LOG", &log);
        std::env::set_var("FAKE_ANSWER", &answer);
        std::env::set_var("FAKE_LIST", root.join("list"));
    }
    (log, answer)
}

#[test]
#[cfg(target_os = "linux")]
fn a_remote_note_is_deleted_through_its_host_and_an_old_host_says_so() {
    use crate::project_notes::store::Host;
    use crate::remote::SshTarget;
    use nex_host::proto::Response;
    let (log, answer) = fake_ssh("delete");
    let (mut h, _dir, _file, agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    let reply = |r: &Response| std::fs::write(&answer, format!("{}\n", serde_json::to_string(r).unwrap())).unwrap();

    std::fs::write(log.parent().unwrap().join("list"), listing("/home/user/project", vec![remote_note("plan.md")])).unwrap();
    reply(&Response::ok());
    ask_delete(&mut h, agents, folder.clone(), "plan.md");
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    until(&mut h, "the request reached the host", |_| std::fs::read_to_string(&log).is_ok_and(|s| s.contains("note_delete")));
    let sent = std::fs::read_to_string(&log).unwrap();
    assert!(sent.contains("plan.md") && sent.contains("/home/user/project"), "{sent}");
    h.frames(3);
    assert!(h.app.chrome.toast.is_none(), "it worked");

    // An older nex-host doesn't know the request.
    reply(&Response::error("bad request: unknown op"));
    ask_delete(&mut h, agents, folder, "plan.md");
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("too old")));
    let said = h.app.chrome.toast.as_ref().map(|t| t.text().to_string()).unwrap_or_default();
    assert!(said.starts_with("Couldn't delete the note") && said.contains("example-host"), "{said}");
}
