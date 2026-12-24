//! Running a note's code block, in the whole app.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Shape, Vec2};

use crate::app::ssh::hosts::direct_target;
use crate::app::tests::notes::project::{FAKE_SSH, ask, fake_ssh, until};
use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::{PaneId, PaneKind};
use crate::project_notes::Folder;
use crate::project_notes::store::Host;
use crate::remote::SshTarget;
use crate::remote::ssh::Server;
use crate::remote::ssh::host::RemoteHost;

/// A shell that has bracketed paste, as `sh` (dash) doesn't.
const BASH: &str = "bash --norc --noprofile -i";

/// A window whose shells run `command`, with an Agents pane: the app and that pane.
fn window_running(command: &str) -> (TestApp, u64) {
    let cfg = Config { command: Some(command.into()), ..Config::default() };
    let mut h = TestApp::new(cfg, Vec2::new(1400.0, 800.0));
    let agents = h.split_agents_beside_shell();
    (h, agents)
}

/// Press Run on a block of note pane `note` holding `code`.
fn run(h: &mut TestApp, note: PaneId, code: &str) {
    h.app.pane_requests.push((note, PaneRequest::RunCode(code.into())));
    h.frames(2);
}

fn toast(h: &TestApp) -> Option<String> {
    h.app.chrome.toast.as_ref().map(|t| t.text().to_string())
}

/// Wait for the toast saying the code didn't run, and give why.
fn why_not(h: &mut TestApp) -> String {
    until(h, "the toast", |h| toast(h).is_some_and(|t| t.starts_with("Didn't run")));
    toast(h).unwrap().trim_start_matches("Didn't run the code block: ").to_string()
}

/// Frames for `time`.
fn run_for(h: &mut TestApp, time: Duration) {
    let end = Instant::now() + time;
    while Instant::now() < end {
        h.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The focused pane, checked to be a terminal alone in the shown tab.
fn run_terminal(h: &TestApp) -> PaneId {
    let id = h.app.focused_pane().expect("a focused pane");
    assert!(h.app.panes.is_terminal(id));
    assert_eq!(h.app.cur_tab().unwrap().root.panes(), vec![id]);
    id
}

fn written(h: &TestApp, id: PaneId) -> String {
    String::from_utf8_lossy(&h.app.panes.terminal(id).unwrap().written.lock().unwrap()).into_owned()
}

/// What `file` holds once a whole line is in it.
fn line_of(h: &mut TestApp, file: &Path) -> String {
    until(h, "the code ran", |_| std::fs::read_to_string(file).is_ok_and(|s| s.ends_with('\n')));
    std::fs::read_to_string(file).unwrap().trim_end().to_string()
}

#[test]
fn run_code_opens_a_tab_in_the_notes_folder() {
    let (mut h, agents) = window_running(BASH);
    let (dir, note) = h.open_new_note(agents, "run-code", "```sh\npwd > out.txt\n```\n");
    let tabs = h.app.tabs.len();

    run(&mut h, note, "pwd > out.txt");
    assert_eq!(h.app.tabs.len(), tabs + 1);
    let first = run_terminal(&h);
    assert!(h.app.tabs.iter().any(|t| t.contains(note)), "the note's tab is still there");
    let ran_in = line_of(&mut h, &dir.path().join("out.txt"));
    assert_eq!(Path::new(&ran_in).canonicalize().unwrap(), dir.path().canonicalize().unwrap());

    run(&mut h, note, "pwd > again.txt");
    assert_eq!(h.app.tabs.len(), tabs + 2, "a tab of its own each time");
    assert_ne!(run_terminal(&h), first);
    line_of(&mut h, &dir.path().join("again.txt"));
}

#[test]
fn a_click_on_run_in_a_note_opens_the_tab_and_runs_it() {
    let (mut h, agents) = window_running(BASH);
    let (dir, _note) = h.open_new_note(agents, "run-code-click", "```sh\necho clicked > out.txt\n```\n");
    let tabs = h.app.tabs.len();
    h.frames(30);
    let at = h.frame(Vec::new()).shapes.iter().find_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == "Run" => Some(t.visual_bounding_rect().center()),
        _ => None,
    });
    h.click(at.expect("a Run button"));
    h.frames(2);
    assert_eq!(h.app.tabs.len(), tabs + 1);
    assert_eq!(line_of(&mut h, &dir.path().join("out.txt")), "clicked");
}

#[test]
fn run_code_never_happens_by_itself() {
    let (mut h, agents) = window_running(BASH);
    let tabs = h.app.tabs.len();
    let (dir, _note) = h.open_new_note(agents, "run-code-idle", "```sh\ntouch ran\n```\n");
    h.frames(30);
    assert_eq!(h.app.tabs.len(), tabs + 1, "only the note's tab");
    assert!(!dir.path().join("ran").exists());
}

#[test]
fn run_code_in_a_folder_that_is_gone_says_so() {
    let (mut h, agents) = window_running(BASH);
    let (dir, note) = h.open_new_note(agents, "run-code-gone", "text\n");
    let tabs = h.app.tabs.len();
    std::fs::remove_dir_all(dir.path()).unwrap();
    run(&mut h, note, "touch ran");
    assert_eq!(h.app.tabs.len(), tabs);
    assert_eq!(toast(&h).as_deref(), Some("Can't run this: the note's folder is gone."));
}

#[test]
fn typing_in_the_new_terminal_first_stops_the_run() {
    // A terminal that never gets to a prompt, so the typing comes first.
    let (mut h, agents) = window_running("sleep 30");
    let (dir, note) = h.open_new_note(agents, "run-code-typed", "text\n");
    run(&mut h, note, "touch ran");
    let id = run_terminal(&h);
    h.app.panes.terminal_mut(id).unwrap().input(b"echo ".to_vec());
    assert_eq!(why_not(&mut h), "you typed in its terminal first.");
    assert_eq!(written(&h, id), "echo ");
    assert!(!dir.path().join("ran").exists());
}

#[test]
fn a_terminal_that_closes_with_code_queued_says_so() {
    let (mut h, agents) = window_running("sleep 30");
    let (_dir, note) = h.open_new_note(agents, "run-code-exit", "text\n");
    run(&mut h, note, "touch ran");
    let id = run_terminal(&h);
    h.app.panes.terminal_mut(id).unwrap().exited = true;
    assert_eq!(why_not(&mut h), "its terminal closed first.");
}

#[test]
fn a_local_note_in_a_connected_window_is_refused() {
    let (mut h, agents) = window_running(BASH);
    let (_dir, note) = h.open_new_note(agents, "run-code-connected", "text\n");
    let tabs = h.app.tabs.len();
    h.app.connect.active = true;
    run(&mut h, note, "touch ran");
    assert_eq!(h.app.tabs.len(), tabs);
    assert_eq!(toast(&h).as_deref(), Some("Can't run this here: the note is on another machine."));
}

/// Open the note of folder `dir` on `target`: its pane.
fn open_on_host(h: &mut TestApp, agents: u64, target: SshTarget, dir: &str) -> PaneId {
    let folder = Folder::remote(Host { target, direct: None }, dir.into());
    ask(h, agents, crate::agents::Request::OpenNote { folder, file: "plan.md".into() });
    let note = h.app.focused_pane().expect("a focused pane");
    assert_eq!(h.app.panes.kind(note), Some(PaneKind::Note));
    note
}

#[test]
fn a_connected_window_runs_in_the_folder_and_waits_for_the_host() {
    let (mut h, agents) = window_running(BASH);
    // A host that is never reached: the pane says so, and nothing may be typed at that.
    let host = Arc::new(RemoteHost::offline(Server { host: "nex-test.invalid".into(), port: 22, user: "me".into() }));
    let target = direct_target(&host);
    h.app.connect.active = true;
    h.app.connect.host = Some(host);
    h.app.track_agents();
    let note = open_on_host(&mut h, agents, target.clone(), "/home/user/project");
    let tabs = h.app.tabs.len();

    run(&mut h, note, "touch ran");
    assert_eq!(h.app.tabs.len(), tabs + 1);
    let id = run_terminal(&h);
    let command = h.app.panes.terminal(id).unwrap().remote.as_ref().unwrap().command.clone();
    assert!(command.is_some_and(|c| c.last().unwrap().contains("/home/user/project")), "the folder is checked there");
    run_for(&mut h, Duration::from_millis(2500));
    assert!(h.app.panes.terminal(id).unwrap().has_pending_command(), "still waiting");
    assert_eq!(written(&h, id), "");

    // A host the window isn't connected to.
    let other = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let note = open_on_host(&mut h, agents, other, "/home/user/other");
    run(&mut h, note, "touch ran");
    assert_eq!(toast(&h).as_deref(), Some("Can't run this: nex isn't connected to the note's host."));
}

/// A stand-in `ssh` whose session runs `session` (`sh`, with the command for the host in
/// `$last`), and a home folder and shell for it: the folder to remove, and that home.
fn ssh_session(name: &str, session: &str) -> (std::path::PathBuf, TempDir) {
    use std::os::unix::fs::PermissionsExt;
    let (log, _answer) = fake_ssh(name);
    let root = log.parent().unwrap().to_path_buf();
    // Anything but a session is a note request, as `FAKE_SSH` answers.
    let notes = FAKE_SSH.trim_start_matches("#!/bin/sh\n");
    let script = format!("#!/bin/sh\ncase \"$*\" in *nex-run*) eval \"last=\\${{$#}}\"; {session}; exit;; esac\n{notes}");
    let path = root.join("bin/ssh");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    let home = TempDir::new(name);
    // The login shell, a stand-in: it shows a prompt with bracketed paste and runs the line
    // pasted there. (A real shell would take the terminal from the stand-in `ssh`, which
    // one at the far end of a real `ssh` can't.)
    let shell = home.path().join("shell");
    let body = "printf '\\033[?2004h$ '\nread -r line\nline=${line#*200~}\neval \"${line%?\\[201~*}\"\nsleep 30\n";
    std::fs::write(&shell, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: the test's own process, before it starts anything that reads the environment.
    unsafe {
        std::env::set_var("HOME", home.path());
        std::env::set_var("SHELL", &shell);
    }
    (root, home)
}

/// Run `code` from a note of folder `dir` on an ssh host: the app and the new terminal.
fn run_over_ssh(dir: &str, code: &str) -> (TestApp, PaneId) {
    let (mut h, agents) = window_running(BASH);
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let note = open_on_host(&mut h, agents, target, dir);
    let tabs = h.app.tabs.len();
    run(&mut h, note, code);
    assert_eq!(h.app.tabs.len(), tabs + 1);
    let id = run_terminal(&h);
    (h, id)
}

#[test]
fn over_ssh_it_runs_in_the_hosts_folder() {
    // The host is this machine: the command for it runs under the stand-in.
    let (root, _home) = ssh_session("run-code-ssh", "sh -c \"$last\"");
    let dir = TempDir::new("run-code-ssh-dir");
    let (mut h, _id) = run_over_ssh(&dir.path().to_string_lossy(), "echo ran > out.txt");
    assert_eq!(line_of(&mut h, &dir.path().join("out.txt")), "ran");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn over_ssh_a_missing_folder_gets_no_code() {
    let (root, home) = ssh_session("run-code-nodir", "sh -c \"$last\"");
    let (mut h, id) = run_over_ssh("/home/user/no-such-folder", "touch \"$HOME/ran\"");
    assert_eq!(why_not(&mut h), "the note's folder couldn't be opened on its host.");
    run_for(&mut h, Duration::from_millis(300));
    assert_eq!(written(&h, id), "");
    assert!(!home.path().join("ran").exists());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn over_ssh_a_password_is_typed_without_losing_the_run() {
    let session = "printf 'password: '; read -r _; sh -c \"$last\"";
    let (root, _home) = ssh_session("run-code-password", session);
    let dir = TempDir::new("run-code-password-dir");
    let (mut h, id) = run_over_ssh(&dir.path().to_string_lossy(), "echo ran > out.txt");
    until(&mut h, "ssh asks", |h| h.app.panes.terminal(id).is_some_and(|t| t.process == "ssh" && t.generation > 0));
    run_for(&mut h, Duration::from_millis(300));
    assert_eq!(written(&h, id), "", "nothing typed at the password prompt");
    h.app.panes.terminal_mut(id).unwrap().input(b"secret\r".to_vec());
    assert_eq!(line_of(&mut h, &dir.path().join("out.txt")), "ran");
    let _ = std::fs::remove_dir_all(root);
}
