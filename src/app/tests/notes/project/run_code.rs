//! Running a note's code block, in the whole app.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Shape, TouchPhase, Vec2};

use crate::app::animation::handoff::Handoff;
use crate::app::connect::DrawnCard;
use crate::app::ssh::hosts::direct_target;
use crate::app::tests::notes::project::{FAKE_SSH, ask, until};
use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::{Axis, PaneId, PaneKind};
use crate::project_notes::Folder;
use crate::project_notes::store::Host;
use crate::remote::SshTarget;
use crate::remote::ssh::Server;
use crate::remote::ssh::host::RemoteHost;
use crate::ui::overlays::toast::Toast;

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
    assert_eq!(toast(&h).as_deref(), Some("Can't run this: the project's folder is gone."));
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

/// Set for the process a test of this file runs again in.
const CHILD: &str = "NEX_RUN_TEST_CHILD";

/// Run `body`, the body of test `name`, in a process of its own whose `ssh` is a stand-in: the session runs `session`
/// (`sh`, with the command for the host in `$last`) with a home folder and login shell of
/// its own. Nothing is set for this process, which `cargo test` shares between tests.
fn with_ssh(name: &str, session: &str, body: impl FnOnce()) {
    use std::os::unix::fs::PermissionsExt;
    if std::env::var_os(CHILD).is_some() {
        return body();
    }
    let root = TempDir::new(name);
    let (bin, home) = (root.path().join("bin"), root.path().join("home"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let executable = |path: &Path, text: &str| {
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    // The login shell, a stand-in called `bash`: it shows a prompt with bracketed paste and
    // runs the line pasted there. (A real shell would take the terminal from the stand-in
    // `ssh`, which one at the far end of a real `ssh` can't.)
    let shell = home.join("bash");
    let prompt = "printf '\\033[?2004h$ '\nread -r line\nline=${line#*200~}\neval \"${line%?\\[201~*}\"\nsleep 30\n";
    executable(&shell, &format!("#!/bin/sh\n{prompt}"));
    // Anything but a session is a note request, as `FAKE_SSH` answers.
    let notes = FAKE_SSH.trim_start_matches("#!/bin/sh\n");
    let session = format!("eval \"last=\\${{$#}}\"; export HOME='{}' SHELL='{}'; {session}; exit", home.display(), shell.display());
    executable(&bin.join("ssh"), &format!("#!/bin/sh\ncase \"$*\" in *nex-run*) {session};; esac\n{notes}"));

    // The test's path without the crate's name, as the test binary takes it.
    let test = format!("{}::{name}", module_path!().split_once("::").expect("a module of the crate").1);
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default());
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([&test, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .env("PATH", path)
        .env("FAKE_LOG", root.path().join("log"))
        .env("FAKE_ANSWER", root.path().join("answer"))
        .env("FAKE_LIST", root.path().join("list"))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&out.stderr));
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
    with_ssh("over_ssh_it_runs_in_the_hosts_folder", "sh -c \"$last\"", || {
        let dir = TempDir::new("run-code-ssh-it's");
        let (mut h, _id) = run_over_ssh(&dir.path().to_string_lossy(), "echo ran > out.txt");
        assert_eq!(line_of(&mut h, &dir.path().join("out.txt")), "ran");
    });
}

#[test]
fn over_ssh_a_missing_folder_gets_no_code() {
    with_ssh("over_ssh_a_missing_folder_gets_no_code", "sh -c \"$last\"", || {
        let (mut h, id) = run_over_ssh("/home/user/no-such-folder", "echo ran");
        assert_eq!(why_not(&mut h), "the project's folder couldn't be opened on its host.");
        assert_eq!(written(&h, id), "");
    });
}

#[test]
fn over_ssh_a_password_is_typed_without_losing_the_run() {
    with_ssh("over_ssh_a_password_is_typed_without_losing_the_run", "printf 'password: '; read -r _; sh -c \"$last\"", || {
        let dir = TempDir::new("run-code-password-dir");
        let (mut h, id) = run_over_ssh(&dir.path().to_string_lossy(), "echo ran > out.txt");
        until(&mut h, "ssh asks", |h| h.app.panes.terminal(id).is_some_and(|t| t.process == "ssh" && t.generation > 0));
        assert_eq!(written(&h, id), "", "nothing typed at the password prompt");
        h.app.panes.terminal_mut(id).unwrap().input(b"secret\r".to_vec());
        assert_eq!(line_of(&mut h, &dir.path().join("out.txt")), "ran");
    });
}

/// A shell whose startup file leaves the note's folder, as `cd ~/work` in `.bashrc` does.
#[test]
fn a_startup_file_that_changes_folder_stops_the_run() {
    let home = TempDir::new("run-code-rc");
    let rc = home.path().join("rc");
    std::fs::write(&rc, "cd /\n").unwrap();
    let (mut h, agents) = window_running(&format!("bash --noprofile --rcfile {} -i", rc.display()));
    let (dir, note) = h.open_new_note(agents, "run-code-rc-note", "text\n");
    run(&mut h, note, "touch ran");
    assert_eq!(why_not(&mut h), "its shell isn't in the project's folder.");
    assert!(!dir.path().join("ran").exists());
}

/// The Run button lowest in the window.
fn lowest_run(h: &mut TestApp) -> egui::Pos2 {
    let out = h.frame(Vec::new());
    let runs = out.shapes.iter().filter_map(|s| match &s.shape {
        Shape::Text(t) if t.galley.text() == "Run" && s.clip_rect.contains_rect(t.visual_bounding_rect()) => Some(t.visual_bounding_rect().center()),
        _ => None,
    });
    runs.max_by(|a, b| a.y.total_cmp(&b.y)).expect("a Run button")
}

#[test]
fn a_press_on_a_toast_over_a_run_button_runs_nothing() {
    for touch in [false, true] {
        let (mut h, agents) = window_running(BASH);
        let blocks = "```sh\necho clicked > out.txt\n```\n".repeat(40);
        let (_dir, _note) = h.open_new_note(agents, "run-code-toast", &blocks);
        h.frames(30);
        let at = lowest_run(&mut h);
        let (tabs, ctx) = (h.app.tabs.len(), h.ctx.clone());
        h.app.chrome.toast = Some(Toast::long(&ctx, "words ".repeat(120)));
        h.frames(30);
        let press = |h: &mut TestApp| if touch { h.tap(at) } else { h.click(at) };
        press(&mut h);
        h.frames(2);
        assert_eq!(h.app.tabs.len(), tabs, "touch {touch}: the press went through the toast");
        // It expires, and at once the button under it is pressed.
        let mut later = h.input(Vec::new());
        later.time = later.time.map(|t| t + 10.0);
        h.frame_with(later);
        assert!(h.app.chrome.toast.is_none(), "expired");
        h.frames(1);
        press(&mut h);
        h.frames(2);
        assert_eq!(h.app.tabs.len(), tabs, "touch {touch}: no calm time after the toast");
        h.frames(30);
        press(&mut h);
        h.frames(2);
        assert_eq!(h.app.tabs.len(), tabs + 1, "touch {touch}: an ordinary press on it then runs");
    }
}

#[test]
fn a_press_through_the_connect_animation_runs_nothing() {
    let (mut h, agents) = window_running(BASH);
    let (_dir, _note) = h.open_new_note(agents, "run-code-handoff", "```sh\necho clicked > out.txt\n```\n");
    h.frames(30);
    let at = lowest_run(&mut h);
    let tabs = h.app.tabs.len();
    let start = h.ctx.input(|i| i.time);
    let drawn = DrawnCard { card: h.screen_rect(), dog: egui::Rect::ZERO, title: "", body: Vec::new() };
    h.app.anim.handoff = Some(Handoff { start, drawn, sidebar: false, painted: 0 });
    h.frames(3);
    assert!(h.app.anim.handoff.is_some(), "still animating");
    h.click(at);
    h.frames(2);
    assert_eq!(h.app.tabs.len(), tabs, "the animation covers it");
}

#[test]
fn a_tap_that_closes_another_panes_edit_menu_runs_nothing() {
    let (mut h, agents) = window_running(BASH);
    let (_dir, note) = h.open_new_note(agents, "run-code-other-menu", "```sh\necho clicked > out.txt\n```\n");
    // A terminal beside the note.
    let ctx = h.ctx.clone();
    h.app.split(&ctx, note, Axis::Horizontal);
    until(&mut h, "prompts", |h| h.app.panes.terminals().all(|(_, t)| t.generation > 0));
    h.frames(30);
    let at = lowest_run(&mut h);
    let tabs = h.app.tabs.len();
    // A finger held on the terminal's prompt selects a word there.
    let word = h.app.frame.term_rects.first().expect("a terminal beside the note").1.min + Vec2::new(12.0, 8.0);
    h.touch(0, TouchPhase::Start, word);
    h.frames(60);
    h.touch(0, TouchPhase::End, word);
    h.frames(30);
    assert!(h.app.edit_menu_rect().is_some_and(|r| !r.contains(at)), "a menu, clear of the button");
    h.tap(at);
    h.frames(30);
    assert!(h.app.edit_menu_items().is_none(), "the tap closed it");
    assert_eq!(h.app.tabs.len(), tabs, "and ran nothing");
    h.tap(at);
    h.frames(2);
    assert_eq!(h.app.tabs.len(), tabs + 1, "the next one runs");
}

#[test]
fn a_note_kept_in_a_folder_runs_in_the_project_too() {
    let (mut h, agents) = window_running(BASH);
    let dir = TempDir::new("run-code-in-folder");
    let kept = dir.path().join(".nex/notes/plans");
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::write(kept.join("a.md"), "# A\n\n```sh\necho clicked > out.txt\n```\n").unwrap();
    let note = h.open_note(agents, dir.path(), "plans/a.md".into());
    h.wait_for_note_text(note);
    h.frames(30);
    let at = lowest_run(&mut h);
    h.click(at);
    h.frames(2);
    assert_eq!(line_of(&mut h, &dir.path().join("out.txt")), "clicked");
}
