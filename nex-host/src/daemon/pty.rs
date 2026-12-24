//! The pty and process an agent runs in: the login shell that starts it, its environment,
//! its terminal's size, and the thread writing to the pane attached to it.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender, TryRecvError, TrySendError};
use std::sync::{Arc, Mutex};

use nex_host::proto;

use crate::daemon::agent::Out;
use crate::util::Locked;

/// The login shell to start programs under, so they get the user's `PATH` (`~/.local/bin`,
/// nvm, …) even though the daemon was started by a non-interactive ssh command. Shells
/// whose `-l -c` works as in sh; anything else gets sh.
fn login_shell() -> String {
    let shell = std::env::var("SHELL").unwrap_or_default();
    let base = shell.rsplit('/').next().unwrap_or("");
    if crate::util::SHELLS.contains(&base) && std::path::Path::new(&shell).exists() { shell } else { "/bin/sh".into() }
}

/// Start `argv` in `cwd` under the login shell (which `exec`s it, so the program keeps the
/// shell's pid), or the login shell itself when `argv` is empty, on a new pty, as the leader of its own session with the pty as its terminal.
pub fn spawn_in_pty(
    argv: &[String],
    env: Option<&[(String, String)]>,
    cwd: &std::path::Path,
    cols: u16,
    rows: u16,
    own_env: HashMap<&'static str, String>,
) -> io::Result<(File, Child)> {
    let (master, slave) = open_pty(cols, rows)?;

    let mut cmd = command(argv, env);
    let path = path_with_own_dir(env);
    cmd.current_dir(cwd).stdin(slave.try_clone()?).stdout(slave.try_clone()?).stderr(slave).envs(own_env).env("PATH", path);
    // What the agent that started the daemon (or asked for this) set for its own commands: with
    // it, what you type in the session would be taken for that agent's.
    let agents = nex_host::clis::ALL.iter().map(|c| c.command_var());
    for key in ["SSH_TTY", "TMUX", "TMUX_PANE", "STY"].into_iter().chain(PARENT_SESSION_VARS).chain(agents) {
        cmd.env_remove(key);
    }
    // SAFETY: the closure runs in the forked child before exec, and only calls setsid, ioctl
    // and signal and reads errno, all async-signal-safe: it allocates nothing and takes no
    // locks.
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            // stdin is the pty: make it this session's terminal.
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            for sig in [libc::SIGCHLD, libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM, libc::SIGALRM, libc::SIGPIPE] {
                libc::signal(sig, libc::SIG_DFL);
            }
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    Ok((File::from(master), child))
}

/// A new pty, `cols` by `rows`: its master and slave ends, both closed on exec.
fn open_pty(cols: u16, rows: u16) -> io::Result<(OwnedFd, OwnedFd)> {
    let (mut master, mut slave) = (-1, -1);
    let mut size = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // Raw pointers: macOS declares these `*mut`, Linux `*const`.
    // SAFETY: openpty writes a descriptor through each of the first two pointers, to `master`
    // and `slave`, and only reads `size`; the name and modes pointers may be null.
    let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null_mut(), &raw mut size) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty succeeded, so `master` is an open descriptor nothing else owns.
    let master = unsafe { OwnedFd::from_raw_fd(master) };
    // SAFETY: the same for `slave`.
    let slave = unsafe { OwnedFd::from_raw_fd(slave) };
    // SAFETY: F_SETFD takes no pointers, and both descriptors are open, owned just above.
    unsafe {
        libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(slave.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
    }
    // UTF-8 line editing (backspace over multi-byte characters), as terminals do.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(mut t) = nex_host::sys::termios(master.as_raw_fd()) {
        t.c_iflag |= libc::IUTF8;
        nex_host::sys::set_termios(master.as_raw_fd(), &t);
    }
    Ok((master, slave))
}

/// What `spawn_in_pty` runs for `argv`, in `env` when one was sent.
fn command(argv: &[String], env: Option<&[(String, String)]>) -> Command {
    match env {
        // A plain shell: the login shell, interactive (in `env` when one was sent).
        _ if argv.is_empty() => {
            let mut cmd = Command::new(login_shell());
            cmd.arg("-l");
            if let Some(env) = env {
                cmd.env_clear().envs(env.iter().filter(|(k, _)| !skip_var(k)).map(|(k, v)| (k, v)));
            }
            cmd
        }
        // The environment of the shell it was started from: run it directly in that.
        Some(env) => {
            let mut cmd = Command::new(&argv[0]);
            cmd.args(&argv[1..]).env_clear().envs(env.iter().filter(|(k, _)| !skip_var(k)).map(|(k, v)| (k, v)));
            cmd
        }
        None => {
            let script = format!("exec {}", argv.iter().map(|a| crate::util::shell_quote(a, false)).collect::<Vec<_>>().join(" "));
            let mut cmd = Command::new(login_shell());
            cmd.args(["-l", "-c", &script]);
            cmd
        }
    }
}

/// `env`'s `PATH` (or the daemon's) with `nex-host` itself on it, for the agent's
/// `nex-host done` and friends.
fn path_with_own_dir(env: Option<&[(String, String)]>) -> String {
    let base_path =
        env.and_then(|e| e.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v.clone())).or_else(|| std::env::var("PATH").ok()).unwrap_or_default();
    match std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_string_lossy().into_owned())) {
        Some(dir) if !base_path.split(':').any(|p| p == dir) => format!("{dir}:{base_path}"),
        _ => base_path,
    }
}

/// What a Claude Code session sets for the commands it runs, naming that session. An agent
/// isn't part of it, even when the daemon or a shell that ran `nex-host` was started from one:
/// passed on, `CLAUDE_CODE_CHILD_SESSION` turns off saving the agent's conversation, so it
/// couldn't be resumed (or woken from sleep).
pub const PARENT_SESSION_VARS: [&str; 10] = [
    "CLAUDECODE",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_PID",
];

/// Variables that describe the terminal a command was typed in, not the one the agent will
/// run in: left out of an environment passed along with `run`.
pub fn skip_var(key: &str) -> bool {
    matches!(
        key,
        "TERM"
            | "COLORTERM"
            | "TERM_PROGRAM"
            | "TERM_PROGRAM_VERSION"
            | "COLUMNS"
            | "LINES"
            | "SHLVL"
            | "PWD"
            | "OLDPWD"
            | "_"
            | "TMUX"
            | "TMUX_PANE"
            | "STY"
            | "WINDOWID"
            | "NEX_HOST"
            | "NEX_AGENT_ID"
            | "NEX_AGENT_NAME"
            | "NEX_SOCK"
    ) || key.starts_with("SSH_TTY")
}

/// What agents see of their terminal (nex's, as in a local pane), and who they are, for
/// `nex-host send` / `done` run inside them.
pub fn agent_env(id: &str, name: &str) -> HashMap<&'static str, String> {
    let sock = nex_host::paths::socket().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    HashMap::from([
        ("TERM", "xterm-256color".to_string()),
        ("COLORTERM", "truecolor".to_string()),
        ("TERM_PROGRAM", "nex".to_string()),
        ("TERM_PROGRAM_VERSION", proto::VERSION.to_string()),
        ("NEX_HOST", "1".to_string()),
        ("NEX_AGENT_ID", id.to_string()),
        ("NEX_AGENT_NAME", name.to_string()),
        ("NEX_SOCK", sock),
    ])
}

pub fn set_size(fd: i32, cols: u16, rows: u16) {
    let size = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: TIOCSWINSZ only reads the `winsize` the reference points at. A bad `fd` only
    // makes it fail.
    unsafe { libc::ioctl(fd, libc::TIOCSWINSZ as _, &size) };
}

/// How many chunks of output may wait for a pane before more are dropped.
const WRITER_QUEUE: usize = 256;

/// What a pane that fell behind is sent once it has caught up: its whole screen, from modes
/// reset (the dropped output may have turned some off), or `None` if it isn't attached any
/// more. It's built under the agent's lock and calls [`Writer::caught_up`] there, so output
/// queued after it can't come before it.
type Resync = Arc<dyn Fn() -> Option<Vec<u8>> + Send + Sync>;

/// The sending end of an attached pane's connection (see [`spawn_writer`]).
#[derive(Clone)]
pub struct Writer {
    tx: SyncSender<Out>,
    /// Output was dropped: more is dropped until the resync goes out.
    stale: Arc<AtomicBool>,
    close: Arc<Mutex<Option<String>>>,
    resync: Arc<Mutex<Option<Resync>>>,
}

impl Writer {
    /// Queue `out` without ever blocking. Output that doesn't fit is dropped, and so is all
    /// that follows until the queue has drained and the pane is sent its whole screen (see
    /// [`Writer::on_resync`]); a `Close` that doesn't fit is sent once the queue drains.
    /// Err: the connection is gone.
    pub fn send(&self, out: Out) -> Result<(), mpsc::SendError<Out>> {
        if matches!(out, Out::Bytes(_)) && self.stale.load(Ordering::Relaxed) {
            return Ok(());
        }
        match self.tx.try_send(out) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(out)) => {
                match out {
                    Out::Bytes(_) => self.stale.store(true, Ordering::Relaxed),
                    Out::Close(line) => *self.close.locked() = Some(line),
                }
                // The queue may have drained since it was full, leaving the thread waiting:
                // an empty chunk wakes it. If this doesn't fit, it has more to get through.
                let _ = self.tx.try_send(Out::Bytes(Vec::new()));
                Ok(())
            }
            Err(TrySendError::Disconnected(o)) => Err(mpsc::SendError(o)),
        }
    }

    /// What to send the pane once it has caught up after falling behind (see [`Resync`]).
    pub fn on_resync(&self, f: impl Fn() -> Option<Vec<u8>> + Send + Sync + 'static) {
        *self.resync.locked() = Some(Arc::new(f));
    }

    /// The resync is being sent: output flows again.
    pub fn caught_up(&self) {
        self.stale.store(false, Ordering::Relaxed);
    }
}

/// The connection to an attached pane: sends what [`crate::daemon::agent::Agent`] queues for
/// it, in order, so a slow network never holds up reading the agent's output. At most
/// [`WRITER_QUEUE`] chunks wait for it: more output is dropped, and as soon as the queue has
/// drained the pane is sent its whole screen in place of what was dropped, so a stalled pane
/// doesn't make the daemon buffer without limit.
pub fn spawn_writer(mut stream: UnixStream) -> Writer {
    let (tx, rx) = mpsc::sync_channel::<Out>(WRITER_QUEUE);
    let w = Writer { tx, stale: Arc::new(AtomicBool::new(false)), close: Arc::new(Mutex::new(None)), resync: Arc::new(Mutex::new(None)) };
    let (stale, close, resync) = (w.stale.clone(), w.close.clone(), w.resync.clone());
    std::thread::spawn(move || {
        loop {
            let out = match rx.try_recv() {
                Ok(out) => out,
                Err(TryRecvError::Empty) if stale.load(Ordering::Relaxed) => {
                    // Caught up after falling behind: the whole screen, in place of what was dropped.
                    let f = resync.locked().clone();
                    match f.and_then(|f| f()) {
                        Some(screen) => {
                            if stream.write_all(&screen).is_err() {
                                break;
                            }
                        }
                        None => stale.store(false, Ordering::Relaxed),
                    }
                    continue;
                }
                Err(TryRecvError::Empty) => match close.locked().take() {
                    Some(line) => Out::Close(line),
                    None => match rx.recv() {
                        Ok(out) => out,
                        Err(_) => break,
                    },
                },
                Err(TryRecvError::Disconnected) => match close.locked().take() {
                    Some(line) => Out::Close(line),
                    None => break,
                },
            };
            match out {
                Out::Bytes(b) => {
                    if stream.write_all(&b).is_err() {
                        break;
                    }
                }
                Out::Close(line) => {
                    let _ = stream.write_all(format!("{}\r\n{line}\r\n", proto::RESET_MODES).as_bytes());
                    break;
                }
            }
        }
        let _ = stream.shutdown(std::net::Shutdown::Both);
        // Gone: the next send finds out, instead of being dropped as stale.
        drop(rx);
        stale.store(false, Ordering::Relaxed);
    });
    w
}

/// The foreground job on `pty` when it isn't `shell` itself (someone ran a program at the
/// shell's prompt): its process group leader's pid and command line.
pub fn foreground(pty: &File, shell: u32) -> Option<(u32, Vec<String>)> {
    // SAFETY: `pty` is an open pty master; tcgetpgrp only reads it.
    let pgrp = unsafe { libc::tcgetpgrp(pty.as_raw_fd()) };
    let pid = u32::try_from(pgrp).ok().filter(|&p| p != 0 && p != shell)?;
    Some((pid, args(pid)?))
}

/// A process's command line, from `/proc/<pid>/cmdline`.
#[cfg(target_os = "linux")]
fn args(pid: u32) -> Option<Vec<String>> {
    let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let out: Vec<String> = raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    (!out.is_empty()).then_some(out)
}

/// A process's command line, from `KERN_PROCARGS2`: an `int` argc, the executable path, NUL
/// padding, then the arguments, each ended by a NUL (then the environment, skipped).
#[cfg(target_os = "macos")]
fn args(pid: u32) -> Option<Vec<String>> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut len = buf.len();
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
    // SAFETY: `buf` is valid for `len` bytes and the kernel writes at most that many.
    let rc = unsafe { libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) };
    if rc != 0 {
        return None;
    }
    let buf = buf.get(..len)?;
    let argc = libc::c_int::from_ne_bytes(buf.get(..size_of::<libc::c_int>())?.try_into().ok()?);
    let rest = &buf[size_of::<libc::c_int>()..];
    let after_path = &rest[rest.iter().position(|&b| b == 0)?..];
    let mut at = &after_path[after_path.iter().position(|&b| b != 0)?..];
    let mut out = Vec::new();
    for _ in 0..argc.max(0) {
        let Ok(arg) = std::ffi::CStr::from_bytes_until_nul(at) else { break };
        out.push(arg.to_string_lossy().into_owned());
        at = &at[arg.to_bytes().len() + 1..];
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn args(_pid: u32) -> Option<Vec<String>> {
    None
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::time::{Duration, Instant};

    use super::*;

    /// Send far more than a pane that isn't reading can hold, failing if that ever blocks.
    fn flood(tx: &Writer) {
        let tx = tx.clone();
        let (done, finished) = mpsc::channel();
        std::thread::spawn(move || {
            for _ in 0..WRITER_QUEUE * 4 {
                assert!(tx.send(Out::Bytes(vec![b'x'; 64 * 1024])).is_ok());
            }
            let _ = done.send(());
        });
        finished.recv_timeout(Duration::from_secs(5)).expect("sending blocked or failed");
    }

    #[test]
    fn a_stalled_pane_is_resynced_as_soon_as_it_drains() {
        let (stream, mut peer) = UnixStream::pair().unwrap();
        let tx = spawn_writer(stream);
        // Not a clone of `tx`: that would keep the writer's thread up for good.
        let stale = tx.stale.clone();
        tx.on_resync(move || {
            stale.store(false, Ordering::Relaxed);
            Some(b"SCREEN".to_vec())
        });
        flood(&tx);
        // Dropped while it's behind.
        assert!(tx.send(Out::Bytes(b"lost".to_vec())).is_ok());
        // The pane reads again; the agent sends nothing more, and still the screen comes.
        peer.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut got = Vec::new();
        let mut buf = vec![0; 1 << 20];
        while !got.ends_with(b"SCREEN") {
            let n = peer.read(&mut buf).expect("the resync");
            assert!(n > 0, "closed early");
            got.extend_from_slice(&buf[..n]);
        }
        assert!(!got.windows(4).any(|w| w == b"lost"));
        // Output flows again, after it.
        tx.send(Out::Bytes(b"next".to_vec())).unwrap();
        let n = peer.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"next");
        // Let go of it, and its thread ends.
        drop(tx);
        assert_eq!(peer.read(&mut buf).unwrap(), 0);
    }

    #[test]
    fn a_close_that_doesnt_fit_arrives_after_the_queue_drains() {
        let (stream, mut peer) = UnixStream::pair().unwrap();
        let tx = spawn_writer(stream);
        flood(&tx);
        assert!(tx.send(Out::Close("bye".into())).is_ok());
        peer.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let got = std::thread::spawn(move || {
            let mut got = Vec::new();
            peer.read_to_end(&mut got).map(|_| got)
        });
        let got = got.join().unwrap().unwrap();
        assert!(got.ends_with(b"bye\r\n"));
        // Everything that was queued came first.
        assert!(got.len() > WRITER_QUEUE * 64 * 1024);
    }

    #[test]
    fn send_fails_once_a_stalled_pane_is_gone() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let tx = spawn_writer(stream);
        flood(&tx);
        drop(peer);
        let start = Instant::now();
        while tx.send(Out::Bytes(vec![0; 10])).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(5), "never noticed");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn send_fails_once_the_pane_is_gone() {
        let (stream, peer) = UnixStream::pair().unwrap();
        let tx = spawn_writer(stream);
        drop(peer);
        let start = Instant::now();
        while tx.send(Out::Bytes(vec![0; 10])).is_ok() {
            assert!(start.elapsed() < Duration::from_secs(2), "send never failed");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Everything `argv` prints in a pty, run with `env` (or the daemon's own environment). What is
    /// still unread when a pty's last program ends can be lost (macOS), so a shell around it says
    /// when it is done and stays until that has been read.
    fn output(argv: &[&str], env: Option<&[(String, String)]>) -> String {
        const DONE: &[u8] = b"<all printed>";
        let script = "\"$@\"; printf '<all %s>' printed; read -r _";
        let argv: Vec<String> = ["/bin/sh", "-c", script, "sh"].iter().chain(argv).map(|s| s.to_string()).collect();
        let (mut master, mut child) = spawn_in_pty(&argv, env, std::path::Path::new("/"), 200, 50, HashMap::new()).unwrap();
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        while !out.ends_with(DONE) {
            let n = master.read(&mut buf).unwrap_or(0);
            assert!(n > 0, "ended early, after: {}", String::from_utf8_lossy(&out));
            out.extend_from_slice(&buf[..n]);
        }
        master.write_all(b"\n").unwrap();
        child.wait().unwrap();
        out.truncate(out.len() - DONE.len());
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn agents_are_not_part_of_the_claude_session_nex_host_was_started_from() {
        let env: Vec<(String, String)> = [("CLAUDE_CODE_CHILD_SESSION", "1"), ("CLAUDECODE", "1"), ("CLAUDE_PID", "42"), ("KEEP_ME", "yes")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let out = output(&["/usr/bin/env"], Some(&env));
        assert!(out.contains("KEEP_ME=yes"), "{out}");
        for key in PARENT_SESSION_VARS {
            assert!(!out.contains(&format!("{key}=")), "{key} leaked into: {out}");
        }
    }

    #[test]
    fn a_session_is_not_run_by_the_agent_nex_host_was_started_from() {
        let vars = || nex_host::clis::ALL.iter().map(|c| c.command_var());
        assert!(vars().count() >= 3);
        let env: Vec<(String, String)> = vars().chain(["KEEP_ME"]).map(|k| (k.to_string(), "1".to_string())).collect();
        let out = output(&["/usr/bin/env"], Some(&env));
        assert!(out.contains("KEEP_ME=1"), "{out}");
        for key in vars() {
            assert!(!out.contains(&format!("{key}=")), "{key} leaked into: {out}");
        }
    }
}
