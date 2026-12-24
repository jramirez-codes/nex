//! Running a note's code block, in the whole app.

use std::path::Path;

use egui::Vec2;

use crate::app::tests::notes::project::{FAKE_SSH, ask, fake_ssh, until};
use crate::app::tests::{TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::{PaneId, PaneKind};
use crate::project_notes::Folder;
use crate::project_notes::store::Host;
use crate::remote::SshTarget;

/// A window whose shells are a real `sh`, with an Agents pane: the app and that pane.
fn sh_window() -> (TestApp, u64) {
    let cfg = Config { command: Some("sh".into()), ..Config::default() };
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

/// The focused pane, checked to be a terminal alone in the shown tab.
fn run_terminal(h: &TestApp) -> PaneId {
    let id = h.app.focused_pane().expect("a focused pane");
    assert!(h.app.panes.is_terminal(id));
    assert_eq!(h.app.cur_tab().unwrap().root.panes(), vec![id]);
    id
}

/// What `file` holds once a whole line is in it.
fn line_of(h: &mut TestApp, file: &Path) -> String {
    until(h, "the code ran", |_| std::fs::read_to_string(file).is_ok_and(|s| s.ends_with('\n')));
    std::fs::read_to_string(file).unwrap().trim_end().to_string()
}

#[test]
fn run_code_opens_a_tab_in_the_notes_folder() {
    let (mut h, agents) = sh_window();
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
fn run_code_never_happens_by_itself() {
    let (mut h, agents) = sh_window();
    let tabs = h.app.tabs.len();
    let (dir, _note) = h.open_new_note(agents, "run-code-idle", "```sh\ntouch ran\n```\n");
    h.frames(30);
    assert_eq!(h.app.tabs.len(), tabs + 1, "only the note's tab");
    assert!(!dir.path().join("ran").exists());
}

#[test]
fn run_code_in_a_folder_that_is_gone_says_so() {
    let (mut h, agents) = sh_window();
    let (dir, note) = h.open_new_note(agents, "run-code-gone", "text\n");
    let tabs = h.app.tabs.len();
    std::fs::remove_dir_all(dir.path()).unwrap();
    run(&mut h, note, "touch ran");
    assert_eq!(h.app.tabs.len(), tabs);
    assert_eq!(toast(&h).as_deref(), Some("Can't run this: the note's folder is gone."));
}

#[test]
fn run_code_on_an_ssh_host_types_nothing_at_a_password_prompt() {
    let (log, _answer) = fake_ssh("run-code-ssh");
    let root = log.parent().unwrap();
    // The session asks for a password; anything else is a note request, as `FAKE_SSH` answers.
    let session = "#!/bin/sh\ncase \"$*\" in *SHELL*) printf 'password: '; sleep 30; exit;; esac\n";
    // Written over the one `fake_ssh` made, which keeps its mode.
    std::fs::write(root.join("bin/ssh"), format!("{session}{}", FAKE_SSH.trim_start_matches("#!/bin/sh\n"))).unwrap();

    let (mut h, agents) = sh_window();
    let _keep = TempDir::new("run-code-ssh");
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, "/home/user/project".into());
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder, file: "plan.md".into() });
    let note = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    let tabs = h.app.tabs.len();

    run(&mut h, note, "touch ran");
    assert_eq!(h.app.tabs.len(), tabs + 1);
    let id = run_terminal(&h);
    until(&mut h, "ssh asks for the password", |h| h.app.panes.terminal(id).is_some_and(|t| t.process == "ssh" && t.generation > 0));
    h.frames(30);
    let t = h.app.panes.terminal(id).unwrap();
    assert!(t.has_pending_command(), "still waiting");
    assert!(t.written.lock().unwrap().is_empty(), "nothing typed");
    let _ = std::fs::remove_dir_all(root);
}
