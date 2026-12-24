//! Tests of running a code block in a terminal.

use std::time::Duration;

use super::{Link, RUN_TIMEOUT, Seen, Step, Unsent, step};

#[test]
fn queued_code_is_sent_only_to_a_prompt_in_the_right_place() {
    let here = Seen {
        over_ssh: false,
        on_host: false,
        started: false,
        missing: false,
        exited: false,
        link: Link::Up,
        bracketed: true,
        in_remote_session: false,
        saw_ssh: false,
        shell: true,
        busy: false,
        waited: Duration::ZERO,
    };
    assert_eq!(step(here), Step::Send);
    // Ready is looked at before the time.
    assert_eq!(step(Seen { waited: RUN_TIMEOUT, ..here }), Step::Send);
    assert_eq!(step(Seen { busy: true, ..here }), Step::Wait);
    assert_eq!(step(Seen { bracketed: false, ..here }), Step::Wait);
    assert_eq!(step(Seen { bracketed: false, waited: RUN_TIMEOUT, ..here }), Step::Drop(Unsent::NoPrompt));
    assert_eq!(step(Seen { shell: false, ..here }), Step::Drop(Unsent::NotAShell));
    assert_eq!(step(Seen { shell: false, bracketed: false, ..here }), Step::Wait);
    assert_eq!(step(Seen { exited: true, ..here }), Step::Drop(Unsent::Closed));

    let ssh = Seen { over_ssh: true, on_host: true, started: true, in_remote_session: true, saw_ssh: true, shell: false, ..here };
    assert_eq!(step(ssh), Step::Send);
    // The `ssh` job holds the terminal, which is as it should be.
    assert_eq!(step(Seen { busy: true, ..ssh }), Step::Send);
    assert_eq!(step(Seen { started: false, ..ssh }), Step::Wait);
    assert_eq!(step(Seen { in_remote_session: false, ..ssh }), Step::Drop(Unsent::SshEnded));
    assert_eq!(step(Seen { in_remote_session: false, bracketed: false, ..ssh }), Step::Drop(Unsent::SshEnded));
    assert_eq!(step(Seen { in_remote_session: false, bracketed: false, saw_ssh: false, ..ssh }), Step::Wait);
    assert_eq!(step(Seen { missing: true, ..ssh }), Step::Drop(Unsent::NoFolder));
    assert_eq!(step(Seen { missing: true, exited: true, ..ssh }), Step::Drop(Unsent::NoFolder));

    // A remote pane of a connected window: no `ssh` of its own to start.
    let pane = Seen { over_ssh: false, started: false, ..ssh };
    assert_eq!(step(pane), Step::Send);
    assert_eq!(step(Seen { bracketed: false, ..pane }), Step::Wait);
    assert_eq!(step(Seen { link: Link::Waiting, ..pane }), Step::Wait);
    assert_eq!(step(Seen { link: Link::Lost, ..pane }), Step::Drop(Unsent::Disconnected));
}

/// What `sh` makes of the script for folder `dir`, with `echo` as the login shell.
#[cfg(unix)]
fn scripted(dir: &str) -> String {
    let out = std::process::Command::new("sh")
        .args(["-c", &super::script(dir, true)])
        .env("SHELL", "/bin/echo")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
#[test]
fn the_script_starts_a_shell_only_in_its_folder() {
    let dir = std::env::temp_dir();
    assert_eq!(scripted(&dir.to_string_lossy()), "\x1b]0;nex-run:started\x07-l\n");
    let gone = scripted("/home/user/no-such-folder");
    assert!(gone.starts_with("\x1b]0;nex-run:missing\x07"), "{gone:?}");
    assert!(!gone.contains("-l\n"), "no shell: {gone:?}");
}

/// Tests with real programs in a terminal, whose process names are read from `/proc`.
#[cfg(target_os = "linux")]
mod programs {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::Unsent;
    use crate::config::Config;
    use crate::terminal::Terminal;
    use crate::terminal::tests::started;

    const PROMPT: &str = "printf '\\033[?2004h$ '";

    /// A terminal running a `sh` script called `file`, so a process of that name, that does
    /// `body` and then waits.
    struct StandIn {
        dir: PathBuf,
        t: Terminal,
        ctx: egui::Context,
        cfg: Config,
    }

    impl StandIn {
        fn new(tag: &str, file: &str, body: &str) -> StandIn {
            use std::os::unix::fs::PermissionsExt;
            let dir = std::env::temp_dir().join(format!("nex-run-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let script = dir.join(file);
            std::fs::write(&script, format!("#!/bin/sh\n{body}\nsleep 30\n")).unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            let (t, ctx, cfg) = started(&[&script.to_string_lossy()]);
            StandIn { dir, t, ctx, cfg }
        }

        /// Handle the terminal's events until nothing is queued, or for `time`.
        fn pump(&mut self, time: Duration) {
            let deadline = Instant::now() + time;
            while self.t.has_pending_command() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(20));
                self.t.process_events(&self.ctx, &self.cfg);
            }
        }

        fn written(&self) -> String {
            String::from_utf8_lossy(&self.t.written.lock().unwrap()).into_owned()
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    const SOON: Duration = Duration::from_secs(10);
    const A_WHILE: Duration = Duration::from_millis(400);

    #[test]
    fn code_is_pasted_and_entered_once_at_a_shells_prompt() {
        let mut s = StandIn::new("prompt", "sh", PROMPT);
        s.t.queue_run("echo one\necho two".into(), false);
        s.pump(SOON);
        let sent = "\x1b[200~echo one\recho two\x1b[201~\r";
        assert_eq!(s.written(), sent);
        s.t.process_events(&s.ctx, &s.cfg);
        assert_eq!(s.written(), sent, "sent once");
        assert_eq!(s.t.take_unsent(), None);
    }

    #[test]
    fn nothing_is_sent_without_bracketed_paste() {
        // As `read -s` in an rc file looks: the shell itself, waiting.
        let mut s = StandIn::new("plain", "sh", "printf 'Passphrase: '");
        s.t.queue_run("echo hi".into(), false);
        s.pump(Duration::from_millis(2500));
        assert_eq!(s.written(), "");
        assert!(s.t.has_pending_command());
    }

    #[test]
    fn a_program_that_is_no_shell_here_gets_nothing() {
        for name in ["ssh", "editor"] {
            let mut s = StandIn::new(name, name, PROMPT);
            s.t.queue_run("echo hi".into(), false);
            s.pump(SOON);
            assert_eq!(s.written(), "");
            assert_eq!(s.t.take_unsent(), Some(Unsent::NotAShell));
            assert_eq!(s.t.take_unsent(), None, "said once");
        }
    }

    #[test]
    fn typing_at_a_local_shell_drops_the_code() {
        let mut s = StandIn::new("typed", "sh", "printf '$ '");
        s.t.queue_run("echo hi".into(), false);
        s.t.input(b"rm ".to_vec());
        assert_eq!(s.t.take_unsent(), Some(Unsent::Typed));
        assert!(!s.t.has_pending_command());
        assert_eq!(s.written(), "rm ");
    }

    #[test]
    fn over_ssh_a_password_keeps_the_code_and_typing_at_the_shell_drops_it() {
        // Bracketed paste before the shell has said it started is not its prompt.
        let body = "printf '\\033[?2004hpassword: '; read x; printf '\\033]0;nex-run:started\\007'";
        let mut s = StandIn::new("password", "ssh", body);
        s.t.queue_run("echo hi".into(), true);
        s.pump(A_WHILE);
        assert_eq!(s.written(), "");
        s.t.input(b"secret\r".to_vec());
        s.pump(SOON);
        assert_eq!(s.written(), "secret\r\x1b[200~echo hi\x1b[201~\r");
        assert_eq!(s.t.take_unsent(), None);

        let mut s = StandIn::new("ssh-typed", "ssh", "sleep 0.5; printf '\\033]0;nex-run:started\\007$ '");
        s.t.queue_run("echo hi".into(), true);
        s.pump(Duration::from_millis(800));
        s.t.input(b"ssh other\r".to_vec());
        assert_eq!(s.t.take_unsent(), Some(Unsent::Typed));
    }

    #[test]
    fn code_for_a_host_never_reaches_a_shell_here() {
        let mut s = StandIn::new("after-ssh", "sh", PROMPT);
        s.t.queue_run("echo hi".into(), true);
        s.pump(SOON);
        assert_eq!(s.written(), "");
        assert_eq!(s.t.take_unsent(), Some(Unsent::SshEnded));
    }

    #[test]
    fn a_terminal_that_exits_says_its_code_did_not_run() {
        let mut s = StandIn::new("exits", "sh", "exit 0");
        s.t.queue_run("echo hi".into(), false);
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::Closed));
    }

    #[test]
    fn a_remote_panes_code_waits_to_be_attached_and_is_dropped_with_the_connection() {
        let link = Arc::new(AtomicUsize::new(0));
        let mut s = StandIn::new("link", "sh", PROMPT);
        s.t.link = Some(link.clone());
        s.t.queue_run("echo hi".into(), false);
        s.pump(A_WHILE);
        assert_eq!(s.written(), "", "not attached");
        link.store(1, Ordering::Relaxed);
        s.pump(SOON);
        assert_eq!(s.written(), "\x1b[200~echo hi\x1b[201~\r");

        // Attached again after a drop: the bracketed paste heard before may not hold.
        link.store(3, Ordering::Relaxed);
        s.t.queue_run("echo again".into(), false);
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::Disconnected));
        assert!(!s.written().contains("again"));
    }
}
