//! Tests for installing and watching `nex-host`.

use super::install::*;
use super::watch::*;
use super::*;
use crate::remote::ssh::Exec;
use crate::remote::transport::Process;
#[cfg(target_os = "linux")]
use crate::remote::transport::Transport;
use nex_host::proto::{self, Session};
use std::io::Write;
#[cfg(unix)]
use std::process::Stdio;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[test]
fn a_watch_line_from_an_older_daemon_says_so() {
    let mut snap = Snapshot::default();
    let line = r#"{"ok":true,"sessions":[],"home":"/home/u","daemon_version":"nex-host 0.12.2 (protocol 3)"}"#;
    snap.update(serde_json::from_str(line).unwrap());
    assert_eq!((snap.state.clone(), snap.daemon_version.as_deref()), (State::Live, Some("nex-host 0.12.2 (protocol 3)")));
    // The new daemon's lines don't: the update is done.
    snap.update(serde_json::from_str(r#"{"ok":true,"sessions":[]}"#).unwrap());
    assert_eq!((snap.daemon_version, snap.home.as_deref()), (None, Some("/home/u")));
}

#[test]
fn a_protocol_4_watch_line_reads_with_its_fields_only() {
    let mut snap = Snapshot::default();
    let line = r#"{"ok":true,"sessions":[{"id":"3fa91c0e","kind":"claude","name":"agent","cwd":"/srv","argv":["claude"],"pid":1,"started":0,"status":"working","last_output":0,"last_input":0}]}"#;
    snap.update(serde_json::from_str(line).unwrap());
    assert_eq!((snap.state.clone(), snap.home.as_deref()), (State::Live, None));
    assert_eq!(snap.sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["3fa91c0e"]);
}

#[test]
fn a_watch_line_goes_into_the_shared_snapshot() {
    let snapshot = Mutex::new(Snapshot { shim: Some(true), ..Default::default() });
    apply_response(&snapshot, serde_json::from_str(r#"{"ok":true,"sessions":[],"home":"/home/u"}"#).unwrap());
    let s = snapshot.lock().unwrap();
    assert_eq!((s.state.clone(), s.home.as_deref(), s.shim), (State::Live, Some("/home/u"), Some(true)));
    assert!(s.updated.is_some());
}

#[test]
fn a_watch_lines_mail_lasts_until_the_next_line() {
    let snapshot = Mutex::new(Snapshot::default());
    let line = r#"{"ok":true,"sessions":[],"mail":[{"id":"m1","from":"a1b2c3d4","to":"e5f6a7b8","kind":"task","sent":1}]}"#;
    apply_response(&snapshot, serde_json::from_str(line).unwrap());
    assert_eq!(snapshot.lock().unwrap().mail.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["m1"]);
    apply_response(&snapshot, serde_json::from_str(r#"{"ok":true,"sessions":[]}"#).unwrap());
    assert!(snapshot.lock().unwrap().mail.is_empty());
}

#[test]
fn backoff_doubles_to_a_ceiling_and_starts_over() {
    let mut b = Backoff::new();
    assert_eq!(b.wait(), RETRY_MIN);
    b.grow();
    assert_eq!(b.wait(), RETRY_MIN * 2);
    // A watch that heard nothing waits longer each time, up to the ceiling.
    assert_eq!(b.ended(false), RETRY_MIN * 4);
    for _ in 0..10 {
        b.ended(false);
    }
    assert_eq!(b.wait(), RETRY_MAX);
    // One that heard from the host starts over.
    assert_eq!(b.ended(true), RETRY_MIN);
}

/// Each error says ssh's failure in its own words.
#[test]
fn host_errors_read() {
    assert_eq!(HostError::from(RemoteError::NeedsLogin).to_string(), "needs a login");
    assert_eq!(HostError::from(RemoteError::Other("connection lost".into())).to_string(), "connection lost");
    assert_eq!(HostError::Unsupported("FreeBSD amd64".into()).to_string(), "no nex-host for FreeBSD amd64");
}

#[test]
fn install_paths_agree() {
    let path = nex_host::paths::INSTALL_PATH;
    assert_eq!(REMOTE_BIN, format!("~/{path}"));
    assert_eq!(REMOTE_BIN_SH, format!("\"$HOME/{path}\""));
    assert!(CHECK_SCRIPT.contains(&format!("p=\"$HOME/{path}\"")));
    assert!(watch_script().contains(&format!("p=\"$HOME/{path}\"")));
    let (dir, file) = path.rsplit_once('/').unwrap();
    assert!(INSTALL_SCRIPT.starts_with(&format!("d=\"$HOME/{dir}\"")));
    assert!(INSTALL_SCRIPT.contains(&format!("\"$d/{file}\"")));
}

#[test]
fn every_install_path_is_install_path() {
    let path = nex_host::paths::INSTALL_PATH;
    let (dir, _) = path.rsplit_once('/').unwrap();
    let folder = format!("{dir}\"");
    let watch = watch_script();
    for (name, text) in [
        ("REMOTE_BIN", REMOTE_BIN),
        ("REMOTE_BIN_SH", REMOTE_BIN_SH),
        ("CHECK_SCRIPT", CHECK_SCRIPT),
        ("watch_script()", &watch),
        ("INSTALL_SCRIPT", INSTALL_SCRIPT),
        ("CONNECT_CHECK", CONNECT_CHECK),
        ("DIRECT_WATCH", DIRECT_WATCH),
        ("CONNECT_COMMAND", crate::remote::ssh::host::CONNECT_COMMAND),
    ] {
        let mut found = text.match_indices(".nex/").peekable();
        assert!(found.peek().is_some(), "{name} no longer names the install path: {text}");
        for (at, _) in found {
            let rest = &text[at..];
            assert!(rest.starts_with(path) || rest.starts_with(&folder), "{name} doesn't use {path}: {text}");
        }
    }
}

fn session(id: &str) -> Session {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": "claude", "name": id, "cwd": "/", "argv": ["claude"], "pid": 1, "started": 0,
        "last_output": 0, "last_input": 0, "status": "idle"
    }))
    .unwrap()
}

/// The watch's read of a command on nex's own connection, on a thread as `watch` runs
/// it; the receiver hears how many lines it read once it has ended.
fn reading(w: &Watch, exec: Exec) -> std::sync::mpsc::Receiver<usize> {
    let (snapshot, stop, slot) = (w.snapshot.clone(), w.stop.clone(), w.running.clone());
    let (tx, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let p = Process::nex(exec, false, ());
        let Run { lines, running, .. } = read(p.stdout, p.running, &snapshot, &stop, &slot, &|| {}, [FIRST_SILENCE, SILENCE]);
        // Ended on the host too, as `watch` does.
        if let Some(r) = running {
            r.exit("");
        }
        let _ = tx.send(lines);
    });
    ended
}

/// Dropping the watch ends the direct connection's `nex-host watch`, and the thread
/// reading it, though no line is on its way.
#[test]
fn dropping_a_direct_watch_stops_its_command() {
    let line = serde_json::to_string(&serde_json::json!({ "ok": true, "sessions": [session("a")], "home": "/home/me" })).unwrap();
    let w = Watch::fake(Snapshot::default());
    let ended = reading(&w, Exec::hanging(format!("{line}\n").as_bytes()));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !w.with_snapshot(|s| s.state == State::Live) {
        assert!(Instant::now() < deadline, "the watch's line never arrived");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(w.with_snapshot(|s| (s.sessions.len(), s.home.clone())), (1, Some("/home/me".into())));
    // Quiet from here on: the read is waiting, and stays so while the watch lives.
    assert!(ended.recv_timeout(Duration::from_millis(200)).is_err(), "still watching");
    let slot = w.running.clone();
    drop(w);
    assert_eq!(ended.recv_timeout(Duration::from_secs(5)).expect("the read ended with the watch"), 1);
    assert!(slot.lock().unwrap().is_none(), "nothing kept of the ended command");
}

/// A watch dropped while its thread was still connecting: the command that then starts
/// is ended at once.
#[test]
fn a_direct_watch_dropped_while_connecting_stops_too() {
    let w = Watch::fake(Snapshot::default());
    w.stop.store(true, Ordering::Relaxed);
    let ended = reading(&w, Exec::hanging(b""));
    assert_eq!(ended.recv_timeout(Duration::from_secs(5)).expect("the read ended"), 0);
}

/// A watch that goes quiet after its first line (the network went, and nothing said
/// so) is ended once its deadline passes, and says why.
#[test]
fn a_watch_that_goes_quiet_is_ended() {
    let line = serde_json::to_string(&serde_json::json!({ "ok": true, "sessions": [] })).unwrap();
    let w = Watch::fake(Snapshot::default());
    let p = Process::nex(Exec::hanging(format!("{line}\n").as_bytes()), false, ());
    let quiet = Duration::from_millis(150);
    let started = Instant::now();
    // The first-line deadline far beyond the bound below, so a slow runner has room and
    // ending under the bound still shows it was the after-first-line deadline that ended it.
    let run = read(p.stdout, p.running, &w.snapshot, &w.stop, &w.running, &|| {}, [Duration::from_secs(30), quiet]);
    assert!(run.silent && run.lines == 1);
    assert!(started.elapsed() >= quiet, "ended before its deadline, after {:?}", started.elapsed());
    assert!(started.elapsed() < quiet + Duration::from_secs(10), "ended after {:?}", started.elapsed());
    assert!(run.running.is_some() && w.running.lock().unwrap().is_none());
}

/// Before the first line the script may still be connecting: the longer deadline.
#[test]
fn a_watch_waits_longer_for_its_first_line() {
    // A script still connecting: nothing yet, and no end.
    let (out, _feed) = std::io::pipe().unwrap();
    let w = Watch::fake(Snapshot::default());
    let p = Process::nex(Exec::hanging(b""), false, ());
    let started = Instant::now();
    let run = read(Box::new(out), p.running, &w.snapshot, &w.stop, &w.running, &|| {}, [Duration::from_millis(300), Duration::from_millis(50)]);
    assert!(run.silent && run.lines == 0);
    assert!(started.elapsed() >= Duration::from_millis(300), "gave up after {:?}", started.elapsed());
}

/// `nex-host watch`'s blank lines keep a quiet watch going without waking the window;
/// the lists between them do wake it. It ends, not silent, when the script does.
#[test]
fn keepalives_keep_a_quiet_watch_going() {
    let (out, mut feed) = std::io::pipe().unwrap();
    let w = Watch::fake(Snapshot::default());
    let p = Process::nex(Exec::hanging(b""), false, ());
    let line = serde_json::to_string(&serde_json::json!({ "ok": true, "sessions": [session("a")] })).unwrap();
    // The read restarts its deadline at every line, so the gap between keepalives must
    // stay under it: a twentieth of it, so a loaded runner's late wakeups (macOS CI
    // overshot 50 ms) can't add up to a silence. Four times the deadline in all.
    let (keepalive, quiet) = (Duration::from_millis(25), Duration::from_millis(500));
    let feeder = std::thread::spawn(move || {
        writeln!(feed, "{line}").unwrap();
        for _ in 0..80 {
            std::thread::sleep(keepalive);
            writeln!(feed).unwrap();
        }
        writeln!(feed, "{line}").unwrap();
    });
    let wakes = std::sync::atomic::AtomicUsize::new(0);
    let wake = || {
        wakes.fetch_add(1, Ordering::Relaxed);
    };
    let started = Instant::now();
    let run = read(Box::new(out), p.running, &w.snapshot, &w.stop, &w.running, &wake, [Duration::from_secs(5), quiet]);
    // Before joining: had the read ended early, the feeder's next write fails, and its
    // panic would hide why.
    assert!(!run.silent, "kept alive, but ended as silent after {:?}", started.elapsed());
    assert!(started.elapsed() >= 3 * quiet, "outlasted its deadline several times over: {:?}", started.elapsed());
    feeder.join().unwrap();
    assert_eq!((run.lines, wakes.load(Ordering::Relaxed), run.check.as_str()), (2, 2, ""), "blank lines are neither lines nor wakes");
    assert_eq!(w.with_snapshot(|s| s.sessions.len()), 1);
}

/// Looking at a snapshot copies nothing (the sessions stay where they are).
#[test]
fn with_snapshot_looks_without_copying() {
    let sessions: Vec<Session> = (0..200).map(|i| session(&format!("s{i}"))).collect();
    let w = Watch::fake(Snapshot { state: State::Live, sessions, ..Default::default() });
    let held = w.with_snapshot(|s| s.sessions.as_ptr());
    assert_eq!(w.with_snapshot(|s| s.sessions.as_ptr()), held, "the watch's own sessions, in place");
    assert_eq!(w.with_snapshot(|s| s.sessions.len()), 200);
}

#[test]
fn picks_the_build_a_host_needs() {
    assert_eq!(target_triple("Linux x86_64"), Some("x86_64-unknown-linux-musl"));
    assert_eq!(target_triple("Linux aarch64\n"), Some("aarch64-unknown-linux-musl"));
    assert_eq!(target_triple("Darwin arm64"), Some("aarch64-apple-darwin"));
    assert_eq!(target_triple("Darwin x86_64"), Some("x86_64-apple-darwin"));
    assert_eq!(target_triple("FreeBSD amd64"), None);
    assert_eq!(target_triple(""), None);
}

#[test]
fn reads_the_install_check() {
    let v = proto::version_line();
    let info = HostInfo::parse(&format!("uname Linux x86_64\nversion {v}\nshim on\n"));
    assert_eq!(info, HostInfo { uname: "Linux x86_64".into(), version: Some(v.clone()), shim: Some(true), gzip: false });
    assert!(HostInfo::parse("uname Linux x86_64\ngzip yes\n").gzip);
    assert!(info.current());
    let missing = HostInfo::parse("uname Darwin arm64\n");
    assert_eq!(missing.version, None);
    assert!(!missing.current() && missing.shim.is_none());
    // One from before `shim`, with the same version: replaced.
    let old = HostInfo::parse(&format!("uname Linux x86_64\nversion {v}\nshim \n"));
    assert_eq!(old.shim, None);
    assert!(!old.current());
}

/// The install's remote half, run here with a local `sh`: a gzipped binary arrives whole.
#[test]
#[cfg(unix)]
fn gzipped_install_unpacks() {
    let home = std::env::temp_dir().join(format!("nex-gz-install-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let program = b"#!/bin/sh\n[ \"$1\" = --version ] && echo 'nex-host test'\n[ \"$1\" = shim ] && echo off\ntrue\n".repeat(50);
    let packed = gzipped(&program).unwrap();
    assert!(packed.len() < program.len() / 4);
    let mut sh = std::process::Command::new("sh")
        .args(["-c", &install_script(true)])
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    sh.stdin.take().unwrap().write_all(&packed).unwrap();
    let out = sh.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(std::fs::read(home.join(".nex/bin/nex-host")).unwrap(), program);
    let info = HostInfo::parse(&String::from_utf8_lossy(&out.stdout));
    assert_eq!((info.version.as_deref(), info.shim), (Some("nex-host test"), Some(false)));
    std::fs::remove_dir_all(&home).unwrap();
}

/// A nex-host from before `connect` (same version line) is caught by name.
#[test]
#[cfg(unix)]
fn connect_check_finds_a_nex_host_without_connect() {
    use std::os::unix::fs::PermissionsExt;
    for (help, expect) in [("  nex-host connect   one connection", true), ("  nex-host watch", false)] {
        let home = std::env::temp_dir().join(format!("nex-connect-check-{}-{expect}", std::process::id()));
        let bin = home.join(".nex/bin");
        std::fs::create_dir_all(&bin).unwrap();
        let p = bin.join("nex-host");
        std::fs::write(&p, format!("#!/bin/sh\necho '{help}'\n")).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).unwrap();
        let out = std::process::Command::new("sh").args(["-c", CONNECT_CHECK]).env("HOME", &home).output().unwrap();
        assert!(out.status.success());
        assert_eq!(String::from_utf8_lossy(&out.stdout).lines().any(|l| l == "connect yes"), expect);
        let _ = std::fs::remove_dir_all(&home);
    }
}

/// The watch's script on a host without nex-host: the install check, and the exit code
/// that says to install.
#[test]
#[cfg(unix)]
fn watch_script_asks_for_an_install() {
    let home = std::env::temp_dir().join(format!("nex-watch-script-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let out = std::process::Command::new("sh").args(["-c", &watch_script()]).env("HOME", &home).output().unwrap();
    assert_eq!(out.status.code(), Some(NEEDS_INSTALL));
    let info = HostInfo::parse(&String::from_utf8_lossy(&out.stdout));
    assert!(!info.uname.is_empty() && info.version.is_none());
    std::fs::remove_dir_all(&home).unwrap();
}

/// The whole path against a stand-in `ssh` that runs the "remote" side here, in a home
/// of its own: install, a second check that doesn't reinstall, and the watch hearing an
/// agent start and end. Changes `PATH`, so it runs on its own:
/// `cargo build -p nex-host --release --target x86_64-unknown-linux-musl` (or the
/// aarch64 one), then `cargo test installs_and_watches -- --ignored`.
#[test]
#[ignore = "needs a built nex-host and changes PATH"]
#[cfg(target_os = "linux")]
fn installs_and_watches_a_host() {
    use std::os::unix::fs::PermissionsExt;

    let root = std::env::temp_dir().join(format!("nex-fake-host-{}", std::process::id()));
    let (bin, home) = (root.join("bin"), root.join("home"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    // Skip ssh's options and the destination; run the command with the fake home.
    let ssh = "#!/bin/sh\nwhile [ $# -gt 0 ]; do [ \"$1\" = -- ] && { shift; break; }; shift; done\nshift\nexport HOME=\"$FAKE_HOME\" NEX_HOST_IDLE_EXIT=2\nexec sh -c \"$1\"\n";
    std::fs::write(bin.join("ssh"), ssh).unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("FAKE_HOME", &home);
    }

    let t = SshTarget { opts: vec![], destination: "fake".into() };
    assert_eq!(ensure(&t).expect("install").shim, Some(false), "no shim until asked");
    install_shim(&t).expect("shim");
    assert!(
        std::fs::read_to_string(home.join(".bashrc")).unwrap_or_default().contains("run -- claude")
            || home.join(".config/fish/conf.d/nex-host.fish").exists()
    );
    assert_eq!(ensure(&t).unwrap().shim, Some(true));
    let installed = home.join(".nex/bin/nex-host");
    let first = std::fs::metadata(&installed).unwrap().modified().unwrap();
    ensure(&t).expect("already installed");
    assert_eq!(std::fs::metadata(&installed).unwrap().modified().unwrap(), first, "not sent again");

    let w = Watch::start(t.clone(), || {});
    let wait = |what: &str, ok: &dyn Fn(&Snapshot) -> bool| {
        let end = Instant::now() + Duration::from_secs(15);
        while !w.with_snapshot(ok) {
            assert!(Instant::now() < end, "timed out waiting for {what}: {:?}", w.with_snapshot(Clone::clone));
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait("the watch", &|s| s.state == State::Live);
    let id = run(&Transport::Ssh(t.clone()), &format!("{REMOTE_BIN_SH} launch --name demo -- sh -c 'sleep 30'"), None).unwrap().trim().to_string();
    wait("the agent", &|s| s.sessions.iter().any(|a| a.id == id && a.name == "demo"));
    assert_eq!(w.with_snapshot(|s| s.home.clone()).as_deref(), Some(home.to_str().unwrap()));
    kill(Reach::Ssh(&t), &id).unwrap();
    wait("it to go", &|s| s.sessions.is_empty());
    drop(w);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_answer_is_the_first_json_line_of_the_output() {
    let r = answer_of(b"\n  \n{\"ok\":true,\"text\":\"hi\"}\n{\"ok\":false}\n");
    assert_eq!((r.ok, r.text.as_deref()), (true, Some("hi")));
}

#[test]
fn output_that_is_no_answer_reads_as_an_old_daemons_bad_request() {
    for output in [&b""[..], b"\n\n", b"usage: nex-host <command>\n  launch ...\n"] {
        let r = answer_of(output);
        assert_eq!(r.failure(), Some(proto::Failure::BadRequest), "{output:?}");
    }
    let r = answer_of(b"usage: nex-host <command>\n");
    assert!(r.error.is_some_and(|e| e.contains("usage: nex-host")));
}

#[test]
fn a_banner_before_the_answer_is_skipped() {
    let r = answer_of(b"Welcome to example-host\n\n{\"ok\":true,\"text\":\"hi\"}\n");
    assert_eq!((r.ok, r.text.as_deref()), (true, Some("hi")));
    let r = answer_of(b"Welcome to example-host\nlast login: today\n");
    assert_eq!(r.failure(), Some(proto::Failure::BadRequest));
    assert!(r.error.is_some_and(|e| e.contains("Welcome to example-host")));
}
