//! Project notes from the Agents pane, in the whole app.
//!
//! - `open`: opening and making notes, each in a pane of its own. Start reading here.
//! - `typing`: keys and text in an open note.
//! - `delete`: deleting a note, the plain cases.
//! - `delete_races`: a delete racing a save, a rename, a listing or another note.
//! - `delete_remote`: deleting a note on an ssh host.
//! - `moving`: moving a note to another folder.
//! - `moving_closes`: closing, quitting or deleting while a note is moved.
//!
//! The helpers here are the ones more than one of these files uses.

mod delete;
mod delete_races;
#[cfg(target_os = "linux")]
mod delete_remote;
#[cfg(target_os = "linux")]
mod moving;
#[cfg(target_os = "linux")]
mod moving_closes;
mod open;
mod typing;

use std::time::{Duration, Instant};

use egui::Vec2;
use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::project_notes::Folder;
use crate::project_notes::store::Identity;

/// A window with an Agents pane focused, and a folder with one note.
pub(super) fn window() -> (TestApp, TempDir, String, u64) {
    let mut h = TestApp::new(Config::default(), Vec2::new(1400.0, 800.0));
    let agents = h.split_agents_beside_shell();
    let dir = TempDir::new("app-notes");
    let file = notes::create(dir.path(), "Plan", "first words\n", &Author::You, now_ms()).map(|n| n.file).unwrap_or_else(|_| "plan.md".into());
    (h, dir, file, agents)
}

pub(super) fn ask(h: &mut TestApp, agents: u64, request: crate::agents::Request) {
    h.app.pane_requests.push((agents, PaneRequest::Agents(request)));
    h.frames(2);
}

pub(super) fn key(h: &mut TestApp, key: egui::Key, modifiers: egui::Modifiers) {
    h.frame(vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
}

/// Frames (10 ms apart) until `done`, for up to 10 s; panics with `what` if it never is.
pub(super) fn until(h: &mut TestApp, what: &str, done: impl Fn(&TestApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(h) {
        assert!(Instant::now() < deadline, "never: {what}");
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `Delete` on the note row of `file` in `folder`, as the Agents pane asks it.
pub(super) fn ask_delete(h: &mut TestApp, agents: u64, folder: Folder, file: &str) {
    let identity = if folder.is_local() { identity(&folder.dir, file) } else { Identity::of(&remote_note(file)) };
    ask(h, agents, crate::agents::Request::DeleteNote { folder, file: file.into(), title: "Plan".into(), identity });
}

/// Which note `file` of the folder at `dir` is now, as its row would carry it.
pub(super) fn identity(dir: &std::path::Path, file: &str) -> Identity {
    Identity::of(notes::list(dir).unwrap().iter().find(|n| n.file == file).expect("the note"))
}

/// A note as a host lists it.
pub(super) fn remote_note(file: &str) -> notes::Note {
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
pub(super) fn listing(dir: &str, listed: Vec<notes::Note>) -> String {
    let folders = Some(vec![nex_host::proto::NoteFolder { dir: dir.into(), notes: listed, error: None }]);
    let response = nex_host::proto::Response { ok: true, folders, ..Default::default() };
    format!("{}\n", serde_json::to_string(&response).unwrap())
}

/// The files of the folder's notes folder that are notes.
pub(super) fn note_files(dir: &TempDir) -> Vec<String> {
    let found = std::fs::read_dir(notes::notes_dir(dir.path())).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect());
    let mut files: Vec<String> = found.unwrap_or_default();
    files.retain(|f| f.ends_with(".md"));
    files
}

/// A window with the note open and text typed into it that isn't saved yet.
pub(super) fn open_with_unsaved_typing() -> (TestApp, TempDir, String, u64, u64) {
    let (mut h, dir, file, agents) = window();
    let id = h.open_note(agents, dir.path(), file.clone());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    h.app.panes.note_mut(id).unwrap().insert_text("typed just before the delete");
    (h, dir, file, agents, id)
}

/// Where closing and doomed panes keep copies under test.
pub(super) fn copies() -> Vec<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("nex-note-pane-state-{}", std::process::id())).join("unsaved-notes");
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

/// Frames for a moment: what a job still running would do has happened.
pub(super) fn settle_jobs(h: &mut TestApp) {
    for _ in 0..30 {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Records the request; a listing is answered with the line in `list` when there is one,
/// anything else with `answer`'s.
#[cfg(target_os = "linux")]
pub(super) const FAKE_SSH: &str = "#!/bin/sh\nread -r line\necho \"$line\" >> \"$FAKE_LOG\"\ncase \"$line\" in *note_list*) [ -f \"$FAKE_LIST\" ] && exec cat \"$FAKE_LIST\";; esac\ncat \"$FAKE_ANSWER\"\n";

/// A stand-in `ssh` that records what it is sent and answers with the line in `answer`.
/// Changes `PATH`: keep the guard it returns until the test is done.
#[cfg(target_os = "linux")]
pub(super) fn fake_ssh(name: &str) -> (std::path::PathBuf, std::path::PathBuf, std::sync::MutexGuard<'static, ()>) {
    use std::os::unix::fs::PermissionsExt;
    let env = crate::project_notes::store::env_lock();
    let root = std::env::temp_dir().join(format!("nex-app-{name}-{}", std::process::id()));
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let (log, answer) = (root.join("log"), root.join("answer"));
    std::fs::write(bin.join("ssh"), FAKE_SSH).unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: under nextest the test's own process; else the other tests that set it wait.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("FAKE_LOG", &log);
        std::env::set_var("FAKE_ANSWER", &answer);
        std::env::set_var("FAKE_LIST", root.join("list"));
    }
    (log, answer, env)
}
