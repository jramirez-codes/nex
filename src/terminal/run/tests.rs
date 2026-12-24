//! Tests of running a code block in a terminal.

use std::time::Duration;

use super::{LOGIN_TIMEOUT, Link, RUN_TIMEOUT, Seen, Step, Unsent, folder, step};

#[test]
fn queued_code_is_sent_only_to_a_prompt_in_the_right_place() {
    let here = Seen {
        over_ssh: false,
        on_host: false,
        started: false,
        missing: false,
        unknown_shell: false,
        exited: false,
        link: Link::Up,
        bracketed: true,
        in_remote_session: false,
        saw_ssh: false,
        shell: true,
        held: false,
        in_folder: true,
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
    // Something reading beside the shell is waited for, as a job is.
    assert_eq!(step(Seen { held: true, ..here }), Step::Wait);
    assert_eq!(step(Seen { held: true, waited: RUN_TIMEOUT, ..here }), Step::Drop(Unsent::Held));
    assert_eq!(step(Seen { held: true, in_folder: false, ..here }), Step::Drop(Unsent::WrongFolder));
    assert_eq!(step(Seen { in_folder: false, ..here }), Step::Drop(Unsent::WrongFolder));
    assert_eq!(step(Seen { busy: true, waited: RUN_TIMEOUT, ..here }), Step::Drop(Unsent::Busy));

    let ssh = Seen { over_ssh: true, on_host: true, started: true, in_remote_session: true, saw_ssh: true, shell: false, ..here };
    assert_eq!(step(ssh), Step::Send);
    // The `ssh` job holds the terminal, which is as it should be.
    assert_eq!(step(Seen { busy: true, ..ssh }), Step::Send);
    assert_eq!(step(Seen { started: false, ..ssh }), Step::Wait);
    assert_eq!(step(Seen { in_remote_session: false, ..ssh }), Step::Drop(Unsent::SshEnded));
    assert_eq!(step(Seen { in_remote_session: false, bracketed: false, ..ssh }), Step::Drop(Unsent::SshEnded));
    assert_eq!(step(Seen { in_remote_session: false, bracketed: false, saw_ssh: false, ..ssh }), Step::Wait);
    assert_eq!(step(Seen { missing: true, ..ssh }), Step::Drop(Unsent::NoFolder));
    assert_eq!(step(Seen { unknown_shell: true, ..ssh }), Step::Drop(Unsent::UnknownShell));
    assert_eq!(step(Seen { in_folder: false, ..ssh }), Step::Drop(Unsent::WrongFolder));
    assert_eq!(step(Seen { started: false, waited: RUN_TIMEOUT, ..ssh }), Step::Wait, "still logging in");
    assert_eq!(step(Seen { started: false, waited: LOGIN_TIMEOUT, ..ssh }), Step::Drop(Unsent::NoLogin));
    assert_eq!(step(Seen { missing: true, exited: true, ..ssh }), Step::Drop(Unsent::NoFolder));

    // A remote pane of a connected window: no `ssh` of its own to start.
    let pane = Seen { over_ssh: false, started: false, ..ssh };
    assert_eq!(step(pane), Step::Send);
    assert_eq!(step(Seen { bracketed: false, ..pane }), Step::Wait);
    assert_eq!(step(Seen { link: Link::Waiting, ..pane }), Step::Wait);
    assert_eq!(step(Seen { link: Link::Lost, ..pane }), Step::Drop(Unsent::Disconnected));
    assert_eq!(step(Seen { link: Link::Waiting, waited: LOGIN_TIMEOUT, ..pane }), Step::Drop(Unsent::NoLogin));
}

/// What `sh` makes of the script for folder `dir`, with `shell` as the login shell.
#[cfg(unix)]
fn scripted(dir: &str, shell: &std::path::Path) -> String {
    let out = std::process::Command::new("sh")
        .args(["-c", &super::script(dir, true)])
        .env("SHELL", shell)
        .env("HOME", "/home/user")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[cfg(unix)]
#[test]
fn the_script_starts_only_a_known_shell_and_only_in_its_folder() {
    use std::os::unix::fs::PermissionsExt;
    // Names that quoting once more would break in some login shell.
    let root = std::env::temp_dir().join(format!("nex-run-script-{}", std::process::id()));
    let dir = root.join("it's a \\ \"$x\" `y` %s! é\nz");
    std::fs::create_dir_all(&dir).unwrap();
    // A login shell called `bash` that says where it was started.
    let shell = root.join("bash");
    std::fs::write(&shell, "#!/bin/sh\npwd -P\n").unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();

    let there = scripted(&dir.to_string_lossy(), &shell);
    assert_eq!(there, format!("\x1b]7;file://localhost/nex-run\x07\x1b]0;nex-run:started:/home/user\x07{}\n", dir.canonicalize().unwrap().display()));
    for dir in [dir.to_string_lossy().into_owned(), "/".into(), "~".into()] {
        let script = super::script(&dir, true);
        assert!(!script.contains('\'') && !script.contains("\\\\"), "{script}");
    }
    let gone = scripted("/home/user/no-such-folder", &shell);
    assert!(gone.starts_with("\x1b]0;nex-run:missing\x07"), "{gone:?}");
    let unknown = scripted("/", std::path::Path::new("/bin/echo"));
    assert!(unknown.starts_with("\x1b]0;nex-run:unknown-shell\x07"), "{unknown:?}");
    assert!(!unknown.contains("-l\n"), "not started: {unknown:?}");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_hosts_report_is_compared_with_the_folder() {
    assert!(folder::same("/srv/app", "/srv/app/", None));
    assert!(folder::same("~/src", "/home/user/src", None));
    assert!(folder::same("~", "/root", None));
    assert!(folder::same("/Users/user/src", "~/src", None));
    assert!(!folder::same("~/src", "/home/user/work/src", None));
    assert!(!folder::same("~", "/home/user/src", None));
    assert!(!folder::same("~/src", "/srv/src", None));
    assert!(!folder::same("/home/user/src", "/home/other/src", None));
    // Where the host says home is.
    assert!(folder::same("~/src", "/var/home/user/src", Some("/var/home/user")));
    assert!(!folder::same("~/src", "/var/home/user/work/src", Some("/var/home/user")));
}

/// Tests with real programs in a terminal, whose process names are read from `/proc`.
#[cfg(target_os = "linux")]
mod programs {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use super::{RUN_TIMEOUT, Unsent};
    use crate::config::Config;
    use crate::terminal::Terminal;
    use crate::terminal::tests::started;

    const PROMPT: &str = "printf '\\033[?2004h$ '";

    /// A terminal running a `sh` script called `file`, so a process of that name, that does
    /// `body` and then waits, with nothing reading the terminal.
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
            std::fs::write(&script, format!("#!/bin/sh\n{body}\nsleep 30 </dev/null\n")).unwrap();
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

        /// Queue `code` for the folder the stand-in runs in.
        fn queue(&mut self, code: &str, on_host: bool) {
            self.t.queue_run(code.into(), on_host, &std::env::current_dir().unwrap());
        }

        /// Handle events until `seen`.
        fn until(&mut self, what: &str, seen: impl Fn(&Terminal) -> bool) {
            let deadline = Instant::now() + SOON;
            while !seen(&self.t) {
                assert!(Instant::now() < deadline, "never: {what}");
                std::thread::sleep(Duration::from_millis(10));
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

    fn started_marker(t: &Terminal) -> bool {
        t.pending_run.as_ref().is_some_and(|r| r.started)
    }

    #[test]
    fn code_is_pasted_and_entered_once_at_a_shells_prompt() {
        let mut s = StandIn::new("prompt", "sh", PROMPT);
        s.queue("echo one\necho two", false);
        s.pump(SOON);
        let sent = "\x1b[200~echo one\recho two\x1b[201~\r";
        assert_eq!(s.written(), sent);
        s.t.process_events(&s.ctx, &s.cfg);
        assert_eq!(s.written(), sent, "sent once");
        assert_eq!(s.t.take_unsent(), None);
    }

    #[test]
    fn nothing_is_sent_without_bracketed_paste_and_the_wait_ends() {
        // As `read -s` in an rc file looks: the shell itself, waiting.
        let mut s = StandIn::new("plain", "sh", "printf 'Passphrase: '");
        s.queue("echo hi", false);
        s.until("the question", |t| t.generation > 0);
        s.until("a second look", |t| t.pending_run.as_ref().is_some_and(|r| !r.waited.is_zero()));
        assert_eq!(s.written(), "");
        // All but the last of the wait, then the rest is added up by the looks.
        let run = s.t.pending_run.as_mut().unwrap();
        run.waited = RUN_TIMEOUT - Duration::from_millis(100);
        run.looked = Instant::now().checked_sub(Duration::from_secs(30));
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::NoPrompt));
        assert_eq!(s.written(), "");
    }

    #[test]
    fn a_job_in_the_foreground_counts_towards_the_wait() {
        let mut s = StandIn::new("job", "sh", "set -m; sleep 30 </dev/null");
        s.queue("echo hi", false);
        s.until("a look at the job", |t| t.job.is_some() && t.pending_run.as_ref().is_some_and(|r| r.looked.is_some()));
        let run = s.t.pending_run.as_mut().unwrap();
        run.waited = RUN_TIMEOUT;
        run.looked = Instant::now().checked_sub(Duration::from_secs(1));
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::Busy));
    }

    #[test]
    fn a_shell_that_left_the_notes_folder_gets_nothing() {
        let mut s = StandIn::new("cd", "sh", &format!("cd /; {PROMPT}"));
        s.queue("echo hi", false);
        s.pump(SOON);
        assert_eq!(s.written(), "");
        assert_eq!(s.t.take_unsent(), Some(Unsent::WrongFolder));
    }

    #[test]
    fn a_child_reading_the_terminal_gets_nothing() {
        // Run by the shell in its own group, as a startup file's `ssh` may be.
        for (tag, body) in [("child", "cat"), ("dev-tty", "sleep 30 </dev/null 3</dev/tty")] {
            let mut s = StandIn::new(tag, "sh", &format!("{PROMPT}; {body}"));
            s.queue("echo hi", false);
            s.until("found", |t| t.pending_run.as_ref().is_some_and(|r| r.held_at.is_some()));
            assert_eq!(s.written(), "", "{body}");
            assert!(s.t.has_pending_command(), "waited for: {body}");
            // The rest of the wait.
            let run = s.t.pending_run.as_mut().unwrap();
            run.waited = RUN_TIMEOUT;
            s.pump(SOON);
            assert_eq!(s.written(), "", "{body}");
            assert_eq!(s.t.take_unsent(), Some(Unsent::Held), "{body}");
        }
    }

    #[test]
    fn a_prompts_helper_that_reads_a_pipe_doesnt_stop_it() {
        // As `gitstatusd` under zsh: a live child of the shell's group, off the terminal.
        let body = format!("tail -f /dev/null </dev/null >/dev/null 2>&1 & {PROMPT}");
        let mut s = StandIn::new("helper", "sh", &body);
        s.queue("echo hi", false);
        s.pump(SOON);
        assert_eq!(s.written(), "\x1b[200~echo hi\x1b[201~\r");
    }

    #[test]
    fn a_program_that_is_no_shell_here_gets_nothing() {
        for name in ["ssh", "editor", "nu"] {
            let mut s = StandIn::new(name, name, PROMPT);
            s.queue("echo hi", false);
            s.pump(SOON);
            assert_eq!(s.written(), "");
            assert_eq!(s.t.take_unsent(), Some(Unsent::NotAShell));
            assert_eq!(s.t.take_unsent(), None, "said once");
        }
    }

    #[test]
    fn typing_at_a_local_shell_drops_the_code() {
        let mut s = StandIn::new("typed", "sh", "printf '$ '");
        s.queue("echo hi", false);
        s.t.input(b"rm ".to_vec());
        assert_eq!(s.t.take_unsent(), Some(Unsent::Typed));
        assert!(!s.t.has_pending_command());
        assert_eq!(s.written(), "rm ");
    }

    #[test]
    fn over_ssh_a_password_keeps_the_code() {
        // Bracketed paste before the shell has said it started is not its prompt.
        let body = "printf '\\033[?2004hpassword: '; read x; printf '\\033]0;nex-run:started:/home/user\\007'";
        let mut s = StandIn::new("password", "ssh", body);
        s.queue("echo hi", true);
        s.until("ssh seen", |t| t.pending_run.as_ref().is_some_and(|r| r.saw_ssh));
        assert_eq!(s.written(), "");
        s.t.input(b"secret\r".to_vec());
        s.pump(SOON);
        assert_eq!(s.written(), "secret\r\x1b[200~echo hi\x1b[201~\r");
        assert_eq!(s.t.take_unsent(), None);
    }

    #[test]
    fn over_ssh_typing_once_the_shell_started_drops_the_code() {
        let mut s = StandIn::new("ssh-typed", "ssh", "read x; printf '\\033]0;nex-run:started:/home/user\\007'; read y");
        s.queue("echo hi", true);
        // Past `input`, which the run is kept through here anyway.
        s.t.write(b"pw\r".to_vec());
        s.until("the shell", started_marker);
        s.t.input(b"ssh other\r".to_vec());
        assert_eq!(s.t.take_unsent(), Some(Unsent::Typed));
        assert!(!s.written().contains("echo hi"));
    }

    #[test]
    fn over_ssh_a_shell_reporting_another_folder_gets_nothing() {
        let report = "printf '\\033]0;nex-run:started:/home/user\\007\\033]7;file://devbox/tmp\\007'";
        let mut s = StandIn::new("ssh-cd", "ssh", &format!("read x; {report}; {PROMPT}"));
        s.queue("echo hi", true);
        s.t.write(b"pw\r".to_vec());
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::WrongFolder));
        assert!(!s.written().contains("echo hi"));
    }

    /// What names the folder may still be on its way when bracketed paste is first seen on.
    #[test]
    fn code_isnt_sent_at_the_first_sight_of_bracketed_paste() {
        let mut s = StandIn::new("settle", "sh", PROMPT);
        s.queue("echo hi", false);
        // (Never seen if the look that sets it sends the code.)
        s.until("the first sight", |t| t.pending_run.as_ref().is_some_and(|r| r.bracketed_since.is_some()));
        s.pump(SOON);
        assert_eq!(s.written(), "\x1b[200~echo hi\x1b[201~\r");
    }

    #[test]
    fn code_for_a_host_never_reaches_a_shell_here() {
        let mut s = StandIn::new("after-ssh", "sh", PROMPT);
        s.queue("echo hi", true);
        s.pump(SOON);
        assert_eq!(s.written(), "");
        assert_eq!(s.t.take_unsent(), Some(Unsent::SshEnded));
    }

    #[test]
    fn a_terminal_that_exits_says_its_code_did_not_run() {
        let mut s = StandIn::new("exits", "sh", "exit 0");
        s.queue("echo hi", false);
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::Closed));
    }

    /// The stand-in as a remote pane of a connected window, attached `link` times over.
    fn remote_pane(s: &mut StandIn, link: &Arc<AtomicUsize>) {
        let server = crate::remote::ssh::Server { host: "nex-test.invalid".into(), port: 22, user: "me".into() };
        let host = Arc::new(crate::remote::ssh::host::RemoteHost::offline(server));
        s.t.remote = Some(crate::terminal::RemotePane { host, session: Arc::default(), keep: false, command: None });
        s.t.link = Some(link.clone());
    }

    #[test]
    fn a_connected_windows_run_is_sent_once_attached_and_dropped_with_the_connection() {
        let link = Arc::new(AtomicUsize::new(0));
        let mut s = StandIn::new("link", "sh", PROMPT);
        remote_pane(&mut s, &link);
        s.queue("echo hi", true);
        s.until("a look", |t| t.pending_run.as_ref().is_some_and(|r| !r.waited.is_zero()));
        assert_eq!(s.written(), "", "not attached");
        link.store(1, Ordering::Relaxed);
        s.pump(SOON);
        let sent = "\x1b[200~echo hi\x1b[201~\r";
        assert_eq!(s.written(), sent);
        s.t.process_events(&s.ctx, &s.cfg);
        assert_eq!(s.written(), sent, "sent once");

        // Attached again after a drop: the bracketed paste heard before may not hold.
        link.store(3, Ordering::Relaxed);
        s.queue("echo again", true);
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::Disconnected));
        assert!(!s.written().contains("again"));
    }

    #[test]
    fn a_connected_windows_missing_folder_gets_nothing() {
        let link = Arc::new(AtomicUsize::new(1));
        let body = format!("read x; printf '\\033]0;nex-run:missing\\007'; {PROMPT}");
        let mut s = StandIn::new("link-missing", "sh", &body);
        remote_pane(&mut s, &link);
        s.queue("echo hi", true);
        s.t.write(b"\r".to_vec());
        s.pump(SOON);
        assert_eq!(s.t.take_unsent(), Some(Unsent::NoFolder));
        assert!(!s.written().contains("echo hi"));
    }

    /// A shell on a host that says where it is in `reports` once it has started, after
    /// saying `before` while ssh was still on its way there.
    fn host_shell(tag: &str, before: &str, reports: &str) -> StandIn {
        let started = "printf '\\033]7;file://localhost/nex-run\\007\\033]0;nex-run:started:/home/user\\007'";
        let body = format!("read x; printf '{before}'; {started}; printf '{reports}'; {PROMPT}");
        let mut s = StandIn::new(tag, "ssh", &body);
        s.queue("echo hi", true);
        s.t.write(b"pw\r".to_vec());
        s.pump(SOON);
        s
    }

    fn osc7(host: &str, path: &std::path::Path) -> String {
        format!("\\033]7;file://{host}{}\\007", path.display())
    }

    fn title(path: &std::path::Path) -> String {
        format!("\\033]0;user@devbox: {}\\007", path.display())
    }

    #[test]
    fn over_ssh_every_folder_the_host_reports_counts_whatever_host_it_names() {
        let (here, there) = (std::env::current_dir().unwrap(), std::path::Path::new("/tmp"));
        let own = crate::platform::hostname();
        for (n, host) in ["", "localhost", own.as_str(), "devbox", "127.0.0.1"].into_iter().enumerate() {
            let mut s = host_shell(&format!("any-{n}"), "", &osc7(host, there));
            assert_eq!(s.t.take_unsent(), Some(Unsent::WrongFolder), "{host:?}");
            assert!(!s.written().contains("echo hi"), "{host:?}");
            let mut s = host_shell(&format!("any-here-{n}"), "", &osc7(host, &here));
            assert_eq!(s.t.take_unsent(), None, "{host:?}");
            assert!(s.written().contains("echo hi"), "{host:?}");
        }
    }

    #[test]
    fn over_ssh_a_title_and_osc_7_must_both_name_the_folder() {
        let (here, there) = (std::env::current_dir().unwrap(), std::path::Path::new("/tmp"));
        for (n, reports) in [osc7("", &here) + &title(there), title(&here) + &osc7("", there), title(there)].into_iter().enumerate() {
            let mut s = host_shell(&format!("both-{n}"), "", &reports);
            assert_eq!(s.t.take_unsent(), Some(Unsent::WrongFolder), "{reports}");
        }
    }

    #[test]
    fn over_ssh_reports_from_before_the_shell_started_dont_count() {
        let there = std::path::Path::new("/tmp");
        for (n, before) in [osc7("", there), osc7("devbox", there), title(there)].into_iter().enumerate() {
            let mut s = host_shell(&format!("before-{n}"), &before, "");
            // The script resets what was reported before it.
            assert_eq!(s.t.take_unsent(), None, "{before}");
            assert!(s.written().contains("echo hi"), "{before}");
        }
    }

    #[test]
    fn a_connected_window_counts_a_report_naming_this_machine() {
        let (here, there) = (std::env::current_dir().unwrap(), std::path::Path::new("/tmp"));
        for (n, report) in [osc7("localhost", there) + &title(&here), osc7("", &here) + &title(there)].into_iter().enumerate() {
            let link = Arc::new(AtomicUsize::new(1));
            let mut s = StandIn::new(&format!("link-report-{n}"), "sh", &format!("read x; printf '{report}'; {PROMPT}"));
            remote_pane(&mut s, &link);
            s.queue("echo hi", true);
            s.t.write(b"\r".to_vec());
            s.pump(SOON);
            assert_eq!(s.t.take_unsent(), Some(Unsent::WrongFolder), "{report}");
        }
    }

    /// As prompts that read git's status do: a helper in the shell's group, with the terminal
    /// as its input, that ends by itself.
    #[test]
    fn a_prompt_helper_that_ends_only_delays_the_run() {
        let dir = std::env::temp_dir().join(format!("nex-run-helper-rc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rc = dir.join("rc");
        std::fs::write(&rc, "PS1='$ '\nPROMPT_COMMAND='exec {f}< <(sleep 2)'\n").unwrap();
        let (mut t, ctx, cfg) = started(&["bash", "--noprofile", "--rcfile", &rc.to_string_lossy(), "-i"]);
        t.queue_run("echo hi".into(), false, &std::env::current_dir().unwrap());
        let deadline = Instant::now() + SOON;
        while t.has_pending_command() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            t.process_events(&ctx, &cfg);
        }
        assert_eq!(t.take_unsent(), None);
        assert!(String::from_utf8_lossy(&t.written.lock().unwrap()).contains("echo hi"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
