//! The one choice every script nex runs on a host makes: through the system `ssh` with a
//! pane's options, on a channel of nex's own connection (`ssh/`), for the host the window
//! is connected to itself, or with `sh` on this machine (for its own `nex-host`).
//! [`Transport`] names the way there; [`Transport::spawn`] starts a script with its stdio
//! piped to this side (a [`Process`], ended through its [`Running`]), and
//! [`Transport::output`] runs one to its end. `exec.rs`, `mic/` and `host/` build on these
//! two, whichever way the host is reached.

use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::remote::error::last_line;
use crate::remote::exec::ExecError;
use crate::remote::pump;
use crate::remote::ssh::host::RemoteHost;
use crate::remote::ssh::{self, Client, Exec, ExecCloser};
use crate::remote::{RemoteError, SshTarget};
use nex_host::util::Locked;

/// How a pane reaches its host.
pub enum Transport {
    /// With the `ssh` program, the way the terminal pane it came from is connected.
    Ssh(SshTarget),
    /// Over nex's own connection to the host the window is a client of.
    Nex(Arc<RemoteHost>),
    /// This machine itself: scripts run under `sh -c` (its own `nex-host`).
    Local,
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Transport({})", self.key())
    }
}

impl PartialEq for Transport {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

/// A script started on the host, its stdio piped to this side.
pub(super) struct Process {
    /// Its input, when [`Transport::spawn`] was asked for one (else it has none).
    pub(super) stdin: Option<Box<dyn Write + Send>>,
    pub(super) stdout: Box<dyn Read + Send>,
    /// Everything `ssh` wrote to stderr, sent once it has ended. A command on nex's own
    /// connection has none.
    pub(super) stderr: Option<Receiver<String>>,
    pub(super) running: Running,
}

/// A started script, as it is ended and as its exit is read.
pub(super) enum Running {
    /// An `ssh` process.
    Ssh { child: Child, target: SshTarget },
    /// A command on nex's own connection. `_keep` (the connection) is held until it's dropped.
    Nex { closer: ExecCloser, status: Arc<Mutex<Option<u32>>>, _keep: Box<dyn Send> },
    /// An `sh` on this machine.
    Local { child: Child },
}

impl Transport {
    /// Identifies the host and the way there: two panes with the same key are on the same
    /// host, and paths from one mean the same files in the other.
    pub fn key(&self) -> String {
        match self {
            Transport::Ssh(t) => {
                let t = t.normalized();
                format!("ssh:{}:{}", t.opts.join(" "), t.destination)
            }
            Transport::Nex(h) => format!("nex:{}", h.server),
            Transport::Local => "local".into(),
        }
    }

    /// The host's name, for titles and messages.
    pub fn label(&self) -> String {
        match self {
            Transport::Ssh(t) => t.host().to_string(),
            Transport::Nex(h) => h.server.host.clone(),
            Transport::Local => "this computer".into(),
        }
    }

    /// Start `script` under `sh` on the host, with a pipe for its input if `stdin`, and its
    /// stdout to read. A process's stderr is drained on a thread of its own, so it never blocks.
    /// On nex's own connection, the host has [`ssh::OPEN_TIMEOUT`] to start it.
    pub(super) fn spawn(&self, script: &str, stdin: bool) -> Result<Process, RemoteError> {
        self.spawn_within(script, stdin, ssh::OPEN_TIMEOUT).map_err(|e| match e {
            ExecError::Remote(e) => e,
            e => RemoteError::Other(e.to_string()),
        })
    }

    /// [`Self::spawn`], giving the host `within` to start it on nex's own connection (an
    /// `ssh` or a local `sh` is started here, at once), and [`ExecError::Timeout`] if it
    /// doesn't.
    pub(super) fn spawn_within(&self, script: &str, stdin: bool, within: Duration) -> Result<Process, ExecError> {
        match self {
            Transport::Ssh(target) => {
                let piped = Piped::start(target.batch_command(script), stdin, "ssh")?;
                Ok(piped.process(|child| Running::Ssh { child, target: target.clone() }))
            }
            Transport::Local => Ok(Piped::start(local_command(script), stdin, "sh")?.process(|child| Running::Local { child })),
            Transport::Nex(host) => {
                let client = connect(host)?;
                // The command goes through the user's login shell: hand the script to `sh`
                // whatever that is.
                let exec = client.exec_with(&ssh::sh_command(script), within).map_err(|e| match e.kind() {
                    std::io::ErrorKind::TimedOut => ExecError::Timeout,
                    _ => RemoteError::Other(e.to_string()).into(),
                })?;
                // The connection stays up until the command is done with it.
                Ok(Process::nex(exec, stdin, client))
            }
        }
    }

    /// Run `script` under `sh` on the host to its end (feeding it `stdin`), and return what
    /// it printed. A script that exits non-zero is an error, as is ssh's own failure.
    pub(super) fn output(&self, script: &str, stdin: Option<&[u8]>) -> Result<Vec<u8>, RemoteError> {
        match self {
            Transport::Ssh(target) => {
                let out = run_to_end(target.batch_command(script), stdin, "ssh")?;
                if let Some(failure) = target.batch_failure(&out) {
                    return Err(failure);
                }
                Ok(out.stdout)
            }
            Transport::Local => {
                let out = run_to_end(local_command(script), stdin, "sh")?;
                if !out.status.success() {
                    let why = last_line(&String::from_utf8_lossy(&out.stderr)).map(|l| format!(": {l}")).unwrap_or_default();
                    return Err(RemoteError::Other(format!("the script here ended with {}{why}", out.status)));
                }
                Ok(out.stdout)
            }
            Transport::Nex(host) => {
                let (status, out) = connect(host)?.run_sh(script, stdin.unwrap_or_default()).map_err(|e| RemoteError::Other(e.to_string()))?;
                if status != 0 {
                    return Err(RemoteError::Other(format!("the host's script exited with {status}")));
                }
                Ok(out)
            }
        }
    }
}

/// `script` under `sh` on this machine.
fn local_command(script: &str) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(script);
    command
}

/// A started process (`ssh`, or `sh` here) with its pipes taken, its stderr being drained.
struct Piped {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    stderr: Receiver<String>,
}

impl Piped {
    /// Start `command`, the program `name`, with a pipe for its input if `stdin`.
    fn start(mut command: Command, stdin: bool, name: &str) -> Result<Piped, RemoteError> {
        let mut child = command
            .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| RemoteError::Other(format!("{name}: {e}")))?;
        let input = child.stdin.take();
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = child.kill();
            return Err(RemoteError::Other(format!("couldn't talk to {name}")));
        };
        match pump::drain("ssh stderr", stderr) {
            Ok(stderr) => Ok(Piped { child, stdin: input, stdout, stderr }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(RemoteError::Other(format!("reading {name}'s errors: {e}")))
            }
        }
    }

    fn process(self, running: impl FnOnce(Child) -> Running) -> Process {
        let stdin = self.stdin.map(|s| Box::new(s) as Box<dyn Write + Send>);
        Process { stdin, stdout: Box::new(self.stdout), stderr: Some(self.stderr), running: running(self.child) }
    }
}

/// Run `command`, the program `name`, to its end, feeding it `stdin`.
fn run_to_end(mut command: Command, stdin: Option<&[u8]>, name: &str) -> Result<Output, RemoteError> {
    let mut child = command
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| RemoteError::Other(format!("{name}: {e}")))?;
    if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(bytes).map_err(|e| RemoteError::Other(format!("sending to the host: {e}")))?;
    }
    child.wait_with_output().map_err(|e| RemoteError::Other(e.to_string()))
}

/// nex's own connection, logged in again if it dropped.
fn connect(host: &RemoteHost) -> Result<Arc<Client>, RemoteError> {
    host.client().map_err(|e| RemoteError::Other(format!("Not connected to {}: {e}", host.server.host)))
}

impl Process {
    /// A command started on nex's own connection, as a [`Process`]. Without `stdin` its input
    /// is ended at once (there's nothing to send). `keep` is held until it's done.
    pub(super) fn nex(exec: Exec, stdin: bool, keep: impl Send + 'static) -> Process {
        let Exec { reader, writer, status, closer } = exec;
        let input = if stdin {
            Some(Box::new(writer) as Box<dyn Write + Send>)
        } else {
            drop(writer);
            None
        };
        Process { stdin: input, stdout: Box::new(reader), stderr: None, running: Running::Nex { closer, status, _keep: Box::new(keep) } }
    }
}

impl Running {
    /// End it now: kill the process, or close its channel (which also ends its stdout). Returns
    /// at once, and does nothing once it has ended.
    pub(super) fn end(&mut self) {
        match self {
            Running::Ssh { child, .. } | Running::Local { child } => {
                let _ = child.kill();
            }
            Running::Nex { closer, .. } => closer.close(),
        }
    }

    /// [`end`](Self::end) it, and wait for a process to go.
    pub(super) fn stop(mut self) {
        self.end();
        if let Running::Ssh { child, .. } | Running::Local { child } = &mut self {
            let _ = child.wait();
        }
    }

    /// Whether it has exited, once its stdout has ended. A command on nex's own connection has
    /// nothing more to go by: it has.
    pub(super) fn exited(&mut self) -> std::io::Result<bool> {
        match self {
            Running::Ssh { child, .. } | Running::Local { child } => Ok(child.try_wait()?.is_some()),
            Running::Nex { .. } => Ok(true),
        }
    }

    /// It's over `ssh`, whose own failure shows in its exit status (255).
    pub(super) fn over_ssh(&self) -> bool {
        matches!(self, Running::Ssh { .. })
    }

    /// How it exited, once its stdout has ended: its exit status, and for an `ssh`, how ssh
    /// failed (see [`RemoteError::of`]) from what it wrote to `stderr`. Waits for a process to
    /// end; a command on nex's own connection is ended on the host too, if it hasn't.
    pub(super) fn exit(self, stderr: &str) -> (Option<i32>, Option<RemoteError>) {
        match self {
            Running::Ssh { mut child, target } => {
                let status = child.wait().ok();
                (status.and_then(|s| s.code()), status.and_then(|s| target.batch_exit(s, stderr)))
            }
            Running::Nex { closer, status, .. } => {
                closer.close();
                let code = *status.locked();
                (code.map(|c| c as i32), None)
            }
            Running::Local { mut child } => (child.wait().ok().and_then(|s| s.code()), None),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn keys() {
        let a = Transport::Ssh(SshTarget { opts: vec!["-p".into(), "2222".into()], destination: "me@box".into() });
        let b = Transport::Ssh(SshTarget {
            opts: vec!["-p".into(), "2222".into(), "-o".into(), "RemoteCommand=none".into()],
            destination: "me@box".into(),
        });
        let c = Transport::Ssh(SshTarget { opts: vec![], destination: "me@box".into() });
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.label(), "box");
    }

    /// A command on nex's own connection: its input ends unless asked for, its output reads
    /// through, and what it keeps goes when it's ended.
    #[test]
    fn a_nex_process_keeps_its_connection_until_done() {
        let (tx, gone) = mpsc::channel::<()>();
        struct Kept(mpsc::Sender<()>);
        impl Drop for Kept {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let mut p = Process::nex(Exec::hanging(b"hi\n"), false, Kept(tx));
        assert!(p.stdin.is_none() && p.stderr.is_none() && !p.running.over_ssh());
        p.running.end();
        let mut out = Vec::new();
        p.stdout.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"hi\n");
        assert!(gone.try_recv().is_err(), "kept while running");
        assert_eq!(p.running.exit(""), (None, None));
        gone.try_recv().expect("let go once done");
    }

    #[cfg(unix)]
    #[test]
    fn local_scripts_run_here() {
        assert_eq!(Transport::Local.output("cat", Some(b"hi")).unwrap(), b"hi");
        let failed = Transport::Local.output("echo first >&2; echo 'no such agent' >&2; exit 3", None).unwrap_err();
        let RemoteError::Other(why) = failed else { panic!("{failed:?}") };
        assert!(why.contains('3') && why.ends_with("no such agent"), "{why}");
    }

    /// `sh -c` as the stand-in for a host: stdout, stderr and the exit come back apart.
    #[cfg(unix)]
    #[test]
    fn drains_stderr_apart() {
        let mut child = std::process::Command::new("sh")
            .args(["-c", "echo out; echo err >&2; exit 3"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let err = crate::remote::pump::drain("test", child.stderr.take().unwrap()).unwrap();
        let mut out = String::new();
        child.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        assert_eq!((out.as_str(), err.recv().unwrap().as_str()), ("out\n", "err\n"));
        assert_eq!(child.wait().unwrap().code(), Some(3));
    }
}
