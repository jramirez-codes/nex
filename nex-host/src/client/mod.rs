//! Talking to the daemon: connecting (starting it first when it isn't running), and one
//! request with its answer.
//!
//! The first command in a process that may start the daemon asks the running one its
//! version (once per process: a pipeline run makes many requests). One older than this
//! program (a newer nex-host has been installed since it started) is replaced when none of
//! its agents is running; while some are, it's kept, and it hands over by itself once they
//! finish (see `daemon/retire.rs`).
//!
//! `recv` takes one message; `recv_all` takes everything waiting in one round trip.
//!
//! It also holds `watch`, `connect` (`connect_stdio`) and `subagent`, the subcommands that
//! are a connection to the daemon. `attach`, the one that takes over the terminal, is in
//! `attach.rs`.

pub mod attach;

use std::io::{self, BufRead, ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nex_host::clis::{self, Running};
use nex_host::proto::{self, Failure, Message, MessageKind, Payload, RECV_BATCH_MAX, Request, Response, Session};
use nex_host::{paths, sys, transcript};

/// How long to wait between tries at connecting to a daemon that's starting.
const START_RETRY: Duration = Duration::from_millis(60);
/// How long an old daemon told to go has to let go of its lock.
const RETIRE_WAIT: Duration = Duration::from_secs(5);
/// What stands for the version of a daemon too old to say.
pub const OLDER: &str = "older";
/// Whether this process has had the daemon's answer to its version.
static VERSION_CHECKED: AtomicBool = AtomicBool::new(false);

/// The running daemon, next to this program.
#[derive(Debug, PartialEq, Eq)]
pub enum Daemon {
    /// The same nex-host, or a newer one.
    Current,
    /// An older one: its version line, or [`OLDER`].
    Older(String),
}

impl Daemon {
    /// What it answered `version` with. One from before `version` calls it a bad request.
    pub fn judge(r: &Response) -> Daemon {
        match (&r.text, &r.error) {
            (Some(v), _) if r.ok && proto::older(v, &proto::version_line()) => Daemon::Older(v.clone()),
            _ if r.failure() == Some(Failure::BadRequest) => Daemon::Older(OLDER.into()),
            _ => Daemon::Current,
        }
    }
}

/// Ask the running daemon (starting one if `start` and none is) its version.
pub fn daemon(start: bool) -> io::Result<Daemon> {
    let mut s = open(start)?;
    proto::write_request(&mut s, &Request::Version)?;
    read_buffered(&s).map(|r| Daemon::judge(&r))
}

/// Connect to the daemon. With `start`, start one if none is running and wait for it, and
/// replace a running one that's older than this program if it has nothing running (checked
/// on this process's first such connection that gets an answer).
pub fn connect(start: bool) -> io::Result<UnixStream> {
    // Marked only once a check got its answer: one that failed is tried again next time.
    if start
        && !VERSION_CHECKED.load(Ordering::Relaxed)
        && let Ok(d) = daemon(true)
    {
        VERSION_CHECKED.store(true, Ordering::Relaxed);
        if let Daemon::Older(old) = d {
            replace(&old);
        }
    }
    open(start)
}

/// An older daemon is running: end it if none of its sessions is running (the next
/// connection starts this one), or say it's still there.
fn replace(old: &str) {
    let Some(mut s) = paths::socket().and_then(|p| UnixStream::connect(p).ok()) else { return };
    let pid = peer_pid(&s);
    let Ok(r) = ask(&mut s, &Request::List) else { return };
    let running = r.sessions.unwrap_or_default().iter().filter(|s| s.exit.is_none()).count();
    if running > 0 {
        let agents = if running == 1 { "1 agent".to_string() } else { format!("{running} agents") };
        eprintln!("nex-host: {} is still running {agents}; it switches to {} when they finish", short(old), short(&proto::version_line()));
        return;
    }
    let Some(pid) = pid.filter(|&p| p > 1 && p != std::process::id() as i32) else { return };
    sys::kill(pid, libc::SIGTERM);
    if let Some(lock) = paths::lock() {
        wait_for_lock(&lock, RETIRE_WAIT);
    }
}

/// `nex-host 0.12.2 (protocol 3)` as `nex-host 0.12.2`; [`OLDER`] as `an older nex-host`.
fn short(line: &str) -> String {
    if line == OLDER {
        return "an older nex-host".into();
    }
    line.split(" (protocol").next().unwrap_or(line).to_string()
}

/// Wait (up to `limit`) until nobody holds the daemon's lock: the old daemon has exited.
fn wait_for_lock(path: &Path, limit: Duration) {
    let Ok(f) = std::fs::OpenOptions::new().write(true).open(path) else { return };
    let start = Instant::now();
    while start.elapsed() < limit {
        if sys::try_lock(&f) {
            // Closing the file lets go of it again.
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The process at the other end of `s`.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_pid(s: &UnixStream) -> Option<i32> {
    // SAFETY: an all-zero `ucred` is a valid value of a plain C struct.
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED writes at most `len` bytes (one `ucred`) through the pointer, which
    // points at `cred`; `s` keeps the socket open for the call.
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut cred).cast(), &mut len) };
    (r == 0 && cred.pid > 0).then_some(cred.pid)
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
fn peer_pid(s: &UnixStream) -> Option<i32> {
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    // SAFETY: LOCAL_PEERPID writes at most `len` bytes (one `pid_t`) through the pointer,
    // which points at `pid`; `s` keeps the socket open for the call.
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &mut len) };
    (r == 0 && pid > 0).then_some(pid)
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", target_os = "ios")))]
fn peer_pid(_: &UnixStream) -> Option<i32> {
    None
}

/// Connect to whatever daemon is running. With `start`, start one if none is and wait for it.
fn open(start: bool) -> io::Result<UnixStream> {
    let sock = paths::socket().ok_or_else(|| io::Error::other("no home folder ($HOME is unset)"))?;
    match UnixStream::connect(&sock) {
        Ok(s) => return Ok(s),
        Err(e) if !start => return Err(io::Error::new(e.kind(), "nex-host isn't running (no sessions)")),
        Err(_) => {}
    }
    spawn_daemon()?;
    let mut last = None;
    for _ in 0..80 {
        std::thread::sleep(START_RETRY);
        match UnixStream::connect(&sock) {
            Ok(s) => return Ok(s),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("the daemon didn't start")))
}

/// Start `nex-host daemon` in a session of its own, with nothing of this process's attached
/// (so the ssh command that ran us can finish).
fn spawn_daemon() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.arg("daemon").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir("/");
    // SAFETY: the closure runs in the forked child before exec, and only calls setsid, which
    // is async-signal-safe: it allocates nothing and takes no locks.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    // Not waited for: it outlives us, and init adopts it.
    cmd.spawn().map(drop)
}

/// Send `request` on `stream` and read the answer line, byte-exact (nothing after it is
/// consumed), for `attach` and `watch`: more of the stream follows.
pub fn ask(stream: &mut UnixStream, request: &Request) -> io::Result<Response> {
    proto::write_request(stream, request)?;
    proto::read_response(stream)
}

/// The answer line, read through a buffer. Only for a stream nothing else follows on: what
/// the buffer took past the line is dropped.
fn read_buffered(stream: &UnixStream) -> io::Result<Response> {
    proto::read_response(&mut io::BufReader::new(stream))
}

/// Connect (starting the daemon if `start`), ask, and fail on an error answer. The answer is
/// read buffered: nothing follows a plain request's.
pub fn request(request: &Request, start: bool) -> io::Result<Response> {
    let r = retrying(request, || {
        let mut stream = connect(start)?;
        proto::write_request(&mut stream, request)?;
        read_buffered(&stream)
    })?;
    r.into_result()
}

/// Send `body` (and its fields) as a message of `kind` from `from` to `to`, starting the
/// daemon if it isn't running. Not typed in while the recipient waits for the user (no
/// `force`).
pub fn send(from: Option<String>, to: impl Into<String>, kind: MessageKind, payload: Payload) -> io::Result<Response> {
    request(&Request::Send { from, to: to.into(), kind, payload, force: false }, true)
}

/// Take the next message for `me` (none: the user) that's from `from`, answers `reply_to`
/// and is of `kind` (each when given), waiting up to `timeout` for one (starting the daemon
/// if it isn't running). `None` when none came in time.
pub fn recv(
    me: Option<String>,
    from: Option<String>,
    reply_to: Option<String>,
    kind: Option<MessageKind>,
    timeout: Duration,
) -> io::Result<Option<Message>> {
    Ok(recv_up_to(me, from, reply_to, kind, timeout, None)?.into_iter().next())
}

/// Like [`recv`], but takes every matching message that's waiting (up to
/// [`RECV_BATCH_MAX`]), oldest first, in one round trip. An older daemon answers with one,
/// which is a batch of one. Empty when none came in time.
pub fn recv_all(
    me: Option<String>,
    from: Option<String>,
    reply_to: Option<String>,
    kind: Option<MessageKind>,
    timeout: Duration,
) -> io::Result<Vec<Message>> {
    recv_up_to(me, from, reply_to, kind, timeout, Some(RECV_BATCH_MAX))
}

/// The one `recv` request behind [`recv`] and [`recv_all`].
fn recv_up_to(
    me: Option<String>,
    from: Option<String>,
    reply_to: Option<String>,
    kind: Option<MessageKind>,
    timeout: Duration,
    max: Option<u32>,
) -> io::Result<Vec<Message>> {
    let timeout_ms = Some(timeout.as_millis() as u64);
    match request(&Request::Recv { me, from, reply_to, kind, timeout_ms, max }, true) {
        Ok(r) => Ok(r.messages.unwrap_or_default()),
        Err(e) if e.kind() == ErrorKind::TimedOut => Ok(vec![]),
        Err(e) => Err(e),
    }
}

/// Agent `id` as the running daemon lists it (exited ones too); none when it isn't
/// listed or no daemon is running. Doesn't start one.
pub fn session(id: &str) -> Option<Session> {
    request(&Request::List, false).ok()?.sessions?.into_iter().find(|s| s.id == id)
}

/// `once`, and once more if it started something on a daemon that's handing over to a newer
/// one (the second try starts the new one).
fn retrying(request: &Request, mut once: impl FnMut() -> io::Result<Response>) -> io::Result<Response> {
    let r = once()?;
    let starts = matches!(request, Request::Launch { .. } | Request::Spawn { .. });
    if starts && r.failure() == Some(Failure::Restarting) {
        return once();
    }
    Ok(r)
}

/// `line` (a [`Response`] from the daemon) marked as coming from an older daemon, `old`.
pub fn mark_older(line: &str, old: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(line) {
        Ok(serde_json::Value::Object(mut o)) => {
            o.insert("daemon_version".into(), old.into());
            serde_json::Value::Object(o).to_string()
        }
        _ => line.to_string(),
    }
}

/// `watch`: the session list as JSON lines, forever. It doesn't start the daemon (that would
/// keep one running for nothing): while none runs it reports no sessions and looks again
/// every couple of seconds, and when the daemon exits it goes back to that. Each line from a
/// daemon older than this program carries its version in `daemon_version`. Whenever
/// `proto::KEEPALIVE_MS` pass with nothing to print, it prints a blank line, so nex hears
/// a lost connection within seconds (and this exits, its stdout gone, as soon as it does).
pub fn watch() -> io::Result<i32> {
    let keepalive = Duration::from_millis(proto::KEEPALIVE_MS);
    let mut out = io::stdout().lock();
    let mut idle_sent: Option<Instant> = None;
    loop {
        match connect(false) {
            Ok(mut stream) => {
                idle_sent = None;
                // An older daemon still running agents: every line says so (see
                // `Response::daemon_version`). It ends the stream when it hands over.
                let old = match daemon(false) {
                    Ok(Daemon::Older(v)) => Some(v),
                    _ => None,
                };
                let mark = |line: &str| match &old {
                    Some(v) => mark_older(line, v),
                    None => line.to_string(),
                };
                let first = ask(&mut stream, &Request::Watch)?;
                writeln!(out, "{}", mark(&serde_json::to_string(&first).map_err(io::Error::other)?))?;
                out.flush()?;
                // A read that waits no longer than the keepalive: when it gives up, that's
                // the blank line's turn.
                stream.set_read_timeout(Some(keepalive))?;
                // Line by line, so each one reaches nex as soon as it's sent. As bytes: a
                // read that timed out keeps what it had of a line, the rest joins it.
                let mut lines = io::BufReader::new(stream);
                let mut line = Vec::new();
                loop {
                    match lines.read_until(b'\n', &mut line) {
                        Ok(0) => break,
                        Ok(_) => {
                            writeln!(out, "{}", mark(String::from_utf8_lossy(&line).trim_end()))?;
                            line.clear();
                        }
                        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => writeln!(out)?,
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) => return Err(e),
                    }
                    out.flush()?;
                }
            }
            Err(_) => {
                if idle_sent.is_none_or(|t| t.elapsed() >= Duration::from_secs(proto::HEARTBEAT_SECS)) {
                    writeln!(out, "{}", serde_json::to_string(&Response::sessions(Vec::new())).map_err(io::Error::other)?)?;
                    idle_sent = Some(Instant::now());
                } else {
                    writeln!(out)?;
                }
                out.flush()?;
                std::thread::sleep(keepalive);
            }
        }
    }
}

/// `connect`: one connection to the daemon (started if it isn't running), carried over stdin
/// and stdout, for a client on an ssh channel without a terminal. It speaks the protocol
/// itself (see `proto`); this ends when either side hangs up.
pub fn connect_stdio() -> io::Result<i32> {
    let stream = connect(true)?;
    let mut to_daemon = stream.try_clone()?;
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut to_daemon);
        // The client is done sending; the daemon may still have output for it.
        let _ = to_daemon.shutdown(std::net::Shutdown::Write);
    });
    let mut from_daemon = stream;
    let mut out = io::stdout().lock();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match from_daemon.read(&mut buf) {
            Ok(0) => return Ok(0),
            Ok(n) => {
                // Each chunk goes out at once: it's a terminal's output.
                out.write_all(&buf[..n])?;
                out.flush()?;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// `subagent`: the tab nex opens on a sub-agent of an agent here. Its transcript, followed
/// until it finishes and then kept on screen; a line saying why when it can't be found.
pub fn subagent(id: &str, sub: &str) -> io::Result<i32> {
    let sessions = request(&Request::List, false).map(|r| r.sessions.unwrap_or_default());
    let path = match &sessions {
        Ok(all) => match all.iter().find(|s| s.id == id).or_else(|| all.iter().find(|s| s.name == id)) {
            Some(s) => clis::by_kind(s.agent_kind()).and_then(|cli| {
                let agent = Running { pid: s.pid, cwd: &s.cwd, session: s.claude.as_ref() };
                cli.subagent_transcript(&cli.home()?, &agent, sub)
            }),
            None => None,
        },
        Err(_) => None,
    };
    let why = match &sessions {
        Err(e) => format!("Can't reach nex-host's daemon here ({e}), so this sub-agent can't be shown."),
        Ok(_) => format!("No transcript for sub-agent {sub} of {id} here: it may have finished a while ago, or its agent has ended."),
    };
    transcript::run(path.as_deref(), &why)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn an_old_daemons_bad_request_reads_as_older() {
        let r = Response::error("bad request: unknown variant `version`, expected one of `launch`, `list`");
        assert_eq!(Daemon::judge(&r), Daemon::Older(OLDER.into()));
        let ours = Response { ok: true, text: Some(proto::version_line()), ..Response::default() };
        assert_eq!(Daemon::judge(&ours), Daemon::Current);
        let old = Response { ok: true, text: Some("nex-host 0.0.1 (protocol 3)".into()), ..Response::default() };
        assert_eq!(Daemon::judge(&old), Daemon::Older("nex-host 0.0.1 (protocol 3)".into()));
        let newer = Response { ok: true, text: Some("nex-host 999.0.0 (protocol 3)".into()), ..Response::default() };
        assert_eq!(Daemon::judge(&newer), Daemon::Current, "a newer daemon is left alone");
        assert_eq!(Daemon::judge(&Response::error("something else")), Daemon::Current);
        assert_eq!(short("nex-host 0.12.2 (protocol 3)"), "nex-host 0.12.2");
        assert_eq!(short(OLDER), "an older nex-host");
    }

    #[test]
    fn a_launch_on_a_retiring_daemon_is_tried_again() {
        let launch =
            Request::Launch { argv: vec!["claude".into()], kind: None, name: None, cwd: None, cols: None, rows: None, env: None, parent: None };
        let tries = Cell::new(0);
        let r = retrying(&launch, || {
            tries.set(tries.get() + 1);
            Ok(if tries.get() == 1 {
                Response::error(proto::RESTARTING)
            } else {
                Response { ok: true, id: Some("a1".into()), ..Response::default() }
            })
        })
        .unwrap();
        assert_eq!((tries.get(), r.id.as_deref()), (2, Some("a1")));

        // Once only, and only what starts something.
        tries.set(0);
        let r = retrying(&launch, || {
            tries.set(tries.get() + 1);
            Ok(Response::error(proto::RESTARTING))
        })
        .unwrap();
        assert_eq!((tries.get(), r.ok), (2, false));
        tries.set(0);
        let _ = retrying(&Request::List, || {
            tries.set(tries.get() + 1);
            Ok(Response::error(proto::RESTARTING))
        });
        assert_eq!(tries.get(), 1);
    }

    #[test]
    fn request_reads_a_buffered_answer() {
        let (a, mut b) = UnixStream::pair().unwrap();
        b.write_all(b"{\"ok\":true,\"id\":\"a1\"}\n{\"ok\":true,\"id\":\"a1\"}\n").unwrap();
        assert_eq!(read_buffered(&a).unwrap().id.as_deref(), Some("a1"));

        let (a, mut b) = UnixStream::pair().unwrap();
        b.write_all(b"{\"ok\":true").unwrap();
        drop(b);
        assert_eq!(read_buffered(&a).unwrap_err().kind(), ErrorKind::UnexpectedEof);
    }

    #[test]
    fn watch_lines_are_marked_with_the_old_version() {
        let line = serde_json::to_string(&Response::sessions(Vec::new())).unwrap();
        let r: Response = serde_json::from_str(&mark_older(&line, "nex-host 0.12.2 (protocol 3)")).unwrap();
        assert_eq!(r.daemon_version.as_deref(), Some("nex-host 0.12.2 (protocol 3)"));
        assert!(r.sessions.is_some());
        assert_eq!(mark_older("not json", "x"), "not json");
    }
}
