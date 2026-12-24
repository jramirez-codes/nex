use std::sync::{Arc, OnceLock};
use std::time::Duration;

use super::title::compose_title;

#[test]
fn a_title_is_the_programs_own_or_its_name_and_directory() {
    let dir = std::path::Path::new("/srv/www");
    assert_eq!(compose_title(None, "", "node", Some(dir)), "Node /srv/www");
    assert_eq!(compose_title(None, "", "node", None), "Node");
    assert_eq!(compose_title(None, "", "", None), "");
    // A program's title labels the pane while that program is in the foreground.
    assert_eq!(compose_title(Some("\u{2733} Claude Code"), "node", "node", Some(dir)), "\u{2733} Claude Code");
    // The shell's prompt title doesn't label what it runs next; a blank one labels nothing.
    assert_eq!(compose_title(Some("me@box: ~"), "fish", "node", Some(dir)), "Node /srv/www");
    assert_eq!(compose_title(Some("  "), "node", "node", None), "Node");
}

/// A stand-in program for a pane to run: a script that sends `titles` as OSC 0 titles and
/// then waits. Returns its folder (to remove) and its path.
#[cfg(target_os = "linux")]
fn titling_script(name: &str, titles: &[&str]) -> (std::path::PathBuf, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("nex-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("spinner");
    let sends: String = titles.iter().map(|t| format!("printf '\\033]0;{t}\\007'\n")).collect();
    std::fs::write(&script, format!("#!/bin/sh\n{sends}sleep 30\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, script)
}

/// The label was built (two clones, a format and a home-folder lookup) on every call,
/// several times per tab per frame; and every title a program set (a spinner sets ten a
/// second) read the foreground process's name, directory and command line again.
#[cfg(target_os = "linux")]
#[test]
fn the_label_is_built_and_the_process_polled_only_on_a_change() {
    use std::time::{Duration, Instant};

    let titles = ["one", "two", "three", "four", "five", "six"];
    let (dir, script) = titling_script("title-cache", &titles);
    let cfg = crate::config::Config::default();
    let ctx = egui::Context::default();
    let size = crate::terminal::GridSize { cols: 80, lines: 24 };
    let mut t = super::Terminal::spawn(1, &cfg, Some(vec![script.to_string_lossy().into_owned()]), None, size, (8, 16), &ctx).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while t.osc_title.as_deref() != Some("six") {
        assert!(Instant::now() < deadline, "no title from the script (got {:?})", t.osc_title);
        std::thread::sleep(Duration::from_millis(20));
        t.process_events(&ctx, &cfg);
    }
    assert_eq!(t.process, "spinner");
    assert_eq!(t.title(), "six");
    // One poll when it started and one for its first title, to learn who set it. The other
    // five came from the same foreground process. (The terminal may merge titles that
    // arrive together, so there can be fewer builds than titles, never more.)
    assert_eq!(t.proc_polls, 2, "a title from the same foreground process polled it again");
    assert!(t.title_builds <= 2 + titles.len(), "{} builds", t.title_builds);

    // Asking for the label, as every frame does for each tab and header, builds nothing.
    let builds = t.title_builds;
    for _ in 0..1000 {
        assert_eq!(t.title(), "six");
    }
    // Nor does a poll that finds the same process in the same directory.
    for _ in 0..5 {
        t.refresh_process_info();
    }
    assert_eq!(t.title_builds, builds);

    // A change to what the label is made of does: the program's title going away...
    t.osc_title = None;
    t.rebuild_title();
    assert_eq!(t.title(), format!("Spinner {}", crate::uri::tilde(t.cwd.as_deref().unwrap())));
    // ...and the poll noticing another directory.
    t.cwd = Some("/nonexistent".into());
    let builds = t.title_builds;
    t.refresh_process_info();
    assert_eq!(t.title_builds, builds + 1);
    assert_ne!(t.cwd.as_deref(), Some(std::path::Path::new("/nonexistent")));
    assert_eq!(t.title(), format!("Spinner {}", crate::uri::tilde(t.cwd.as_deref().unwrap())));
    drop(t);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quotes_only_what_needs_it() {
    let line = |argv: &[&str]| argv.iter().map(|a| nex_host::util::shell_quote(a, false)).collect::<Vec<_>>().join(" ");
    assert_eq!(line(&["npm", "run", "dev"]), "npm run dev");
    assert_eq!(line(&["python3", "-m", "http.server", "--bind=127.0.0.1"]), "python3 -m http.server --bind=127.0.0.1");
    assert_eq!(line(&["echo", "a b", "it's", ""]), r"echo 'a b' 'it'\''s' ''");
    assert_eq!(line(&["ls", "~", "$HOME", "*.rs"]), "ls '~' '$HOME' '*.rs'");
}
/// Ctrl+G from a pane ssh'd into a host whose shell names its directory only in the
/// window title opened the Changes pane in the remote home as soon as a program there
/// (Claude Code, vim, tmux) put up a title of its own.
#[cfg(target_os = "linux")]
#[test]
fn an_ssh_session_keeps_its_directory_under_a_programs_title() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    let dir = std::env::temp_dir().join(format!("nex-remote-cwd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Stands in for `ssh`: the process is called that, and its output is what a remote
    // shell's prompt and then a program it runs would send.
    let ssh = dir.join("ssh");
    std::fs::write(&ssh, "#!/bin/sh\nprintf '\\033]0;me@devbox: ~/src/nex\\007'\nprintf '\\033]0;\\342\\234\\263 Claude Code\\007'\nsleep 30\n")
        .unwrap();
    std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o755)).unwrap();

    let cfg = crate::config::Config::default();
    let ctx = egui::Context::default();
    let size = crate::terminal::GridSize { cols: 80, lines: 24 };
    let mut t = super::Terminal::spawn(1, &cfg, Some(vec![ssh.to_string_lossy().into_owned()]), None, size, (8, 16), &ctx).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while t.osc_title.as_deref() != Some("\u{2733} Claude Code") {
        assert!(Instant::now() < deadline, "no title from the fake ssh (got {:?})", t.osc_title);
        std::thread::sleep(Duration::from_millis(20));
        t.process_events(&ctx, &cfg);
    }
    assert_eq!(t.process, "ssh");
    assert_eq!(t.remote_cwd().as_deref(), Some("~/src/nex"));
    drop(t);
    let _ = std::fs::remove_dir_all(dir);
}

/// A terminal running `argv` that has started and whose first output is drained.
#[cfg(target_os = "linux")]
fn started(argv: &[&str]) -> (super::Terminal, egui::Context, crate::config::Config) {
    let cfg = crate::config::Config::default();
    let ctx = egui::Context::default();
    let size = crate::terminal::GridSize { cols: 80, lines: 24 };
    let argv = argv.iter().map(|a| (*a).to_string()).collect();
    let mut t = super::Terminal::spawn(1, &cfg, Some(argv), None, size, (8, 16), &ctx).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    t.process_events(&ctx, &cfg);
    (t, ctx, cfg)
}

#[cfg(target_os = "linux")]
#[test]
fn a_typed_keys_echo_is_handled_in_the_same_frame() {
    use std::time::{Duration, Instant};

    let (mut t, ctx, cfg) = started(&["/bin/cat"]);
    let before = t.generation;
    t.input(b"a".to_vec());
    assert!(t.await_echo(&ctx, &cfg, Duration::from_millis(500)), "no echo for the key");
    assert!(t.generation > before);
    assert!(t.term.lock().grid().display_iter().any(|cell| cell.c == 'a'), "the echo isn't in the grid");
    // Nothing typed since: no waiting.
    let start = Instant::now();
    assert!(!t.await_echo(&ctx, &cfg, Duration::from_millis(500)));
    assert!(start.elapsed() < Duration::from_millis(5), "an idle frame waited {:?}", start.elapsed());
}

#[cfg(target_os = "linux")]
#[test]
fn await_echo_waits_no_longer_than_its_timeout() {
    use std::time::{Duration, Instant};

    let (mut t, ctx, cfg) = started(&["/bin/sh", "-c", "stty -echo; sleep 30"]);
    t.input(b"a".to_vec());
    let start = Instant::now();
    assert!(!t.await_echo(&ctx, &cfg, Duration::from_millis(20)));
    assert!(start.elapsed() < Duration::from_millis(200), "waited {:?}", start.elapsed());
}

#[test]
fn hidden_panes_titles_dont_repaint_at_once() {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    use alacritty_terminal::event::EventListener;

    use super::{Event, EventProxy};

    /// The delay of the repaint `event` asks for, if it asks for one.
    fn repaint_for(event: Event, visible: bool) -> Option<Duration> {
        let (tx, _rx) = std::sync::mpsc::channel();
        let ctx = egui::Context::default();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        ctx.set_request_repaint_callback(move |info| log.lock().unwrap().push(info.delay));
        let proxy = EventProxy { tx, ctx: Arc::new(OnceLock::from(ctx)), visible: Arc::new(AtomicBool::new(visible)) };
        proxy.send_event(event);
        let seen = seen.lock().unwrap();
        seen.first().copied()
    }

    let title = || Event::Title("x".into());
    let hidden = repaint_for(title(), false).expect("a hidden pane's title is drawn eventually");
    assert!(hidden >= Duration::from_millis(200), "{hidden:?}");
    assert_eq!(repaint_for(Event::Bell, false), Some(Duration::ZERO));
    assert_eq!(repaint_for(Event::Wakeup, false), None);
    assert_eq!(repaint_for(title(), true), Some(Duration::ZERO));
}

/// How long a keystroke takes to reach a frame, before and after `await_echo`.
///
/// The echo's arrival time `e` is measured for real (`input` to the `Wakeup`). Before,
/// the echo is only seen by a later frame: frames start every 16.7 ms (the 60 Hz pacer),
/// the key is sent at an offset `o` (varied evenly over the keystrokes) into one, so the
/// frames after it start at `16.7 - o`, `33.3 - o`..., and the first starting after `e`
/// draws the echo. After, the frame waits up to `ECHO_WAIT` for it: `e` if that is in
/// time, else the same frame as before (having waited for nothing).
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement, not a test"]
fn measure_keystroke_to_frame_latency() {
    use std::time::Instant;

    use super::ECHO_WAIT;

    let (mut t, ctx, cfg) = started(&["/bin/cat"]);
    let frame = 1000.0 / 60.0;
    let (mut before, mut after, mut in_time) = (Vec::new(), Vec::new(), 0);
    let keys = 200;
    for n in 0..keys {
        std::thread::sleep(Duration::from_millis(5));
        t.process_events(&ctx, &cfg);
        let offset = frame * f64::from(n) / f64::from(keys);
        let sent = Instant::now();
        t.input(b"x".to_vec());
        let got = t.await_echo(&ctx, &cfg, Duration::from_millis(100));
        assert!(got, "no echo");
        let echo = sent.elapsed().as_secs_f64() * 1000.0;
        let mut next = frame - offset;
        while next < echo {
            next += frame;
        }
        before.push(next);
        if echo <= ECHO_WAIT.as_secs_f64() * 1000.0 {
            in_time += 1;
            after.push(echo);
        } else {
            after.push(ECHO_WAIT.as_secs_f64() * 1000.0 + next);
        }
    }
    let stats = |v: &mut Vec<f64>| {
        v.sort_by(|a, b| a.total_cmp(b));
        format!("median {:.2} ms, p95 {:.2} ms, max {:.2} ms", v[v.len() / 2], v[v.len() * 95 / 100], v[v.len() - 1])
    };
    eprintln!("keystroke -> frame, before: {}", stats(&mut before));
    eprintln!("keystroke -> frame, after:  {}", stats(&mut after));
    eprintln!("echo within {ECHO_WAIT:?}: {in_time} of {keys} keystrokes");
}

#[test]
fn queued_code_is_sent_only_to_a_prompt_in_the_right_place() {
    use super::{RunState, RunStep, run_step};
    use std::time::Duration;

    let here = RunState { over_ssh: false, bracketed: true, in_remote_session: false, busy: false, drawn: true, waited: Duration::ZERO };
    let secs = Duration::from_secs;
    assert_eq!(run_step(here), RunStep::Send);
    assert_eq!(run_step(RunState { busy: true, ..here }), RunStep::Wait);
    assert_eq!(run_step(RunState { drawn: false, ..here }), RunStep::Wait);
    // A shell without bracketed paste.
    let plain = RunState { bracketed: false, ..here };
    assert_eq!(run_step(plain), RunStep::Wait);
    assert_eq!(run_step(RunState { waited: Duration::from_millis(1999), ..plain }), RunStep::Wait);
    assert_eq!(run_step(RunState { waited: secs(2), ..plain }), RunStep::Send);
    assert_eq!(run_step(RunState { waited: secs(2), busy: true, ..plain }), RunStep::Wait);
    assert_eq!(run_step(RunState { waited: secs(2), drawn: false, ..plain }), RunStep::Wait);
    // Time running out never sends.
    assert_eq!(run_step(RunState { waited: secs(60), ..here }), RunStep::Drop);
    assert_eq!(run_step(RunState { waited: secs(60), ..plain }), RunStep::Drop);
    assert_eq!(run_step(RunState { waited: secs(60), busy: true, ..plain }), RunStep::Drop);

    let ssh = RunState { over_ssh: true, in_remote_session: true, ..here };
    assert_eq!(run_step(ssh), RunStep::Send);
    // The `ssh` job holds the terminal, which is as it should be.
    assert_eq!(run_step(RunState { busy: true, ..ssh }), RunStep::Send);
    assert_eq!(run_step(RunState { in_remote_session: false, ..ssh }), RunStep::Drop);
    assert_eq!(run_step(RunState { bracketed: false, waited: secs(59), ..ssh }), RunStep::Wait);
    assert_eq!(run_step(RunState { bracketed: false, in_remote_session: false, ..ssh }), RunStep::Wait);
    assert_eq!(run_step(RunState { bracketed: false, waited: secs(60), ..ssh }), RunStep::Drop);
}

/// A terminal running a `sh` script called `file` that does `body` and then waits, with the
/// script's folder (to remove).
#[cfg(unix)]
fn stand_in(tag: &str, file: &str, body: &str) -> (std::path::PathBuf, super::Terminal, egui::Context, crate::config::Config) {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("nex-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join(file);
    std::fs::write(&script, format!("#!/bin/sh\n{body}\nsleep 30\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (t, ctx, cfg) = started(&[&script.to_string_lossy()]);
    (dir, t, ctx, cfg)
}

/// Handle the terminal's events until `done`, or for `time`.
#[cfg(unix)]
fn pump(
    t: &mut super::Terminal,
    ctx: &egui::Context,
    cfg: &crate::config::Config,
    time: std::time::Duration,
    done: impl Fn(&super::Terminal) -> bool,
) {
    let deadline = std::time::Instant::now() + time;
    while !done(t) && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
        t.process_events(ctx, cfg);
    }
}

#[cfg(unix)]
fn written(t: &super::Terminal) -> String {
    String::from_utf8_lossy(&t.written.lock().unwrap()).into_owned()
}

#[cfg(unix)]
#[test]
fn queued_code_is_pasted_and_entered_once_at_a_prompt() {
    use std::time::Duration;
    let (dir, mut t, ctx, cfg) = stand_in("run-prompt", "shell", "printf '\\033[?2004h$ '");
    t.queue_run("echo one\necho two".into(), false);
    assert!(t.has_pending_command());
    pump(&mut t, &ctx, &cfg, Duration::from_secs(10), |t| !t.has_pending_command());
    let sent = "\x1b[200~echo one\recho two\x1b[201~\r";
    assert_eq!(written(&t), sent);
    pump(&mut t, &ctx, &cfg, Duration::from_millis(300), |_| false);
    assert_eq!(written(&t), sent, "sent once");
    assert!(!t.take_unsent());
    drop(t);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn queued_code_waits_a_while_for_bracketed_paste() {
    use std::time::Duration;
    let (dir, mut t, ctx, cfg) = stand_in("run-plain", "shell", "printf '$ '");
    t.queue_run("echo hi".into(), false);
    pump(&mut t, &ctx, &cfg, Duration::from_millis(500), |_| false);
    assert_eq!(written(&t), "", "not due yet");
    assert!(t.has_pending_command());
    pump(&mut t, &ctx, &cfg, Duration::from_secs(10), |t| !t.has_pending_command());
    assert_eq!(written(&t), "echo hi\r");
    drop(t);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn queued_code_for_a_host_goes_to_ssh() {
    use std::time::Duration;
    let (dir, mut t, ctx, cfg) = stand_in("run-ssh", "ssh", "printf '\\033[?2004h$ '");
    t.queue_run("echo hi".into(), true);
    pump(&mut t, &ctx, &cfg, Duration::from_secs(10), |t| !t.has_pending_command());
    assert_eq!(written(&t), "\x1b[200~echo hi\x1b[201~\r");
    assert!(!t.take_unsent());
    drop(t);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn queued_code_for_a_host_never_reaches_a_shell_here() {
    use std::time::Duration;
    let (dir, mut t, ctx, cfg) = stand_in("run-after-ssh", "shell", "printf '\\033[?2004h$ '");
    t.queue_run("echo hi".into(), true);
    pump(&mut t, &ctx, &cfg, Duration::from_secs(10), |t| !t.has_pending_command());
    assert_eq!(written(&t), "");
    assert!(t.take_unsent());
    assert!(!t.take_unsent(), "said once");
    drop(t);
    let _ = std::fs::remove_dir_all(dir);
}
