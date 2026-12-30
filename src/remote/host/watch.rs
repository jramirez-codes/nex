//! Watching a host's agents: [`Snapshot`], the retry backoff, [`Watch`] and the thread that
//! reads `nex-host watch`.

use std::io::{BufRead, BufReader, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use nex_host::proto::{self, Response, Sent, Session};
use nex_host::util::Locked;

use crate::remote::error::last_line;
use crate::remote::host::install::{HostInfo, NEEDS_INSTALL, install, watch_script};
use crate::remote::host::{HostError, run};
use crate::remote::ssh::host::RemoteHost;
use crate::remote::transport::{Running, Transport};
use crate::remote::{RemoteError, SshTarget};

/// Wait this long before trying a host again after it failed, doubling up to [`RETRY_MAX`].
pub(super) const RETRY_MIN: Duration = Duration::from_secs(3);
pub(super) const RETRY_MAX: Duration = Duration::from_secs(60);
/// How long the watch may go quiet before its connection counts as gone and it starts over:
/// `nex-host watch` sends something at least every [`proto::KEEPALIVE_MS`] (a blank line when
/// nothing changed), so this is three of those missed, and a second for the network. The
/// ssh keepalives would take 30 s (nex's own connection) to a minute (`ssh`) to notice.
pub(super) const SILENCE: Duration = Duration::from_millis(3 * proto::KEEPALIVE_MS + 1000);
/// Before the first line, the script is still connecting (and maybe checking the install):
/// ssh's own timeouts cover that, so this only catches one that never gets anywhere.
pub(super) const FIRST_SILENCE: Duration = Duration::from_secs(30);

/// How watching a host is going.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Checking or installing `nex-host`, or connecting.
    Connecting,
    Live,
    Failed(HostError),
}

/// What's known about a host's agents.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub state: State,
    /// As of the last line `watch` sent (kept while reconnecting: the agents are still
    /// running on the host).
    pub sessions: Vec<Session>,
    /// The messages agents there sent each other in the few seconds before the last line.
    pub mail: Vec<Sent>,
    /// The host's home folder, for `~/…`.
    pub home: Option<String>,
    /// When the last line came.
    pub updated: Option<Instant>,
    /// Whether the shim is on, once the install check has run.
    pub shim: Option<bool>,
    /// The version of the daemon `watch` reaches when it's older than the installed
    /// nex-host: kept running for its agents, it hands over once they finish.
    pub daemon_version: Option<String>,
}

impl Snapshot {
    /// Take in a line `watch` sent.
    pub(super) fn update(&mut self, r: Response) {
        self.state = State::Live;
        self.sessions = r.sessions.unwrap_or_default();
        self.mail = r.mail;
        self.home = r.home.or(self.home.take());
        self.daemon_version = r.daemon_version;
        self.updated = Some(Instant::now());
    }
}

impl Default for Snapshot {
    fn default() -> Self {
        Self { state: State::Connecting, sessions: Vec::new(), mail: Vec::new(), home: None, updated: None, shim: None, daemon_version: None }
    }
}

/// Take a line `watch` sent into the snapshot.
pub(super) fn apply_response(snapshot: &Mutex<Snapshot>, r: Response) {
    if let Ok(mut s) = snapshot.lock() {
        s.update(r);
    }
}

/// How long to wait before trying a host again: [`RETRY_MIN`], doubling up to [`RETRY_MAX`]
/// while it keeps failing.
pub(super) struct Backoff {
    wait: Duration,
}

impl Backoff {
    pub(super) fn new() -> Self {
        Backoff { wait: RETRY_MIN }
    }

    /// The wait before the next try.
    pub(super) fn wait(&self) -> Duration {
        self.wait
    }

    /// The host failed again: wait twice as long next time.
    pub(super) fn grow(&mut self) {
        self.wait = (self.wait * 2).min(RETRY_MAX);
    }

    /// The host answered: start over.
    fn reset(&mut self) {
        self.wait = RETRY_MIN;
    }

    /// A watch ended. The wait before the next one: short again if this one `heard` from the
    /// host, longer than the last if it didn't.
    pub(super) fn ended(&mut self, heard: bool) -> Duration {
        if heard {
            self.reset()
        } else {
            self.grow()
        }
        self.wait
    }
}

/// One host being watched: a thread that installs `nex-host` if needed, then keeps a
/// `nex-host watch` running, reconnecting when it drops. Dropping it stops the watch.
pub struct Watch {
    pub(super) snapshot: Arc<Mutex<Snapshot>>,
    pub(super) stop: Arc<AtomicBool>,
    /// The watch's script running now, ended to stop it.
    pub(super) running: Arc<Mutex<Option<Running>>>,
}

impl Watch {
    pub fn start(target: SshTarget, wake: impl Fn() + Send + 'static) -> Self {
        Self::over(Transport::Ssh(target), wake)
    }

    /// Watch the host the window is connected to itself (Android, `--remote`), over that
    /// connection: there's no `ssh` program to run, and login already put this nex's
    /// `nex-host` there.
    pub fn start_direct(host: Arc<RemoteHost>, wake: impl Fn() + Send + 'static) -> Self {
        Self::over(Transport::Nex(host), wake)
    }

    /// Watch this machine's own `nex-host`. It's only watched when it's installed, and never
    /// installed here.
    pub fn start_local(wake: impl Fn() + Send + 'static) -> Self {
        Self::over(Transport::Local, wake)
    }

    fn over(transport: Transport, wake: impl Fn() + Send + 'static) -> Self {
        let w = Watch::fake(Snapshot::default());
        let (snapshot, stop, running) = (w.snapshot.clone(), w.stop.clone(), w.running.clone());
        let _ = std::thread::Builder::new().name("nex-host-watch".into()).spawn(move || watch(&transport, &snapshot, &stop, &running, &wake));
        w
    }

    /// A watch that connects nowhere, showing `snapshot`: what the others start from, and
    /// for tests.
    pub fn fake(snapshot: Snapshot) -> Self {
        Watch { snapshot: Arc::new(Mutex::new(snapshot)), stop: Arc::default(), running: Arc::default() }
    }

    /// What `read` makes of the snapshot, looked at in place: nothing is copied. `read` runs
    /// with the snapshot locked, so it should only look.
    pub fn with_snapshot<R>(&self, read: impl FnOnce(&Snapshot) -> R) -> R {
        match self.snapshot.lock() {
            Ok(s) => read(&s),
            Err(_) => read(&Snapshot::default()),
        }
    }

    /// The shim was just installed (by nex).
    pub fn set_shim(&self, on: bool) {
        if let Ok(mut s) = self.snapshot.lock() {
            s.shim = Some(on);
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // The watch's thread is reading the script's output: ending it ends that read.
        if let Some(r) = self.running.locked().as_mut() {
            r.end();
        }
    }
}

/// The watch's script: over `ssh` it checks the version first (see [`watch_script`]); on nex's
/// own connection login already put this nex's nex-host there.
fn script(transport: &Transport) -> String {
    match transport {
        Transport::Ssh(_) => watch_script(),
        Transport::Nex(_) | Transport::Local => DIRECT_WATCH.to_string(),
    }
}

/// What [`Watch`]'s thread runs: `nex-host watch` on the host, again whenever it ends
/// (installing nex-host first when the script says to), until told to stop.
fn watch(transport: &Transport, snapshot: &Mutex<Snapshot>, stop: &AtomicBool, slot: &Mutex<Option<Running>>, wake: &dyn Fn()) {
    let set_state = |state: State| {
        if let Ok(mut s) = snapshot.lock()
            && s.state != state
        {
            s.state = state;
            drop(s);
            wake();
        }
    };
    let mut retry = Backoff::new();
    while !stop.load(Ordering::Relaxed) {
        let process = match transport.spawn(&script(transport), false) {
            Ok(p) => p,
            Err(e) => {
                set_state(State::Failed(e.into()));
                sleep(stop, retry.wait());
                retry.grow();
                continue;
            }
        };
        let Run { lines, check, running, silent } = read(process.stdout, process.running, snapshot, stop, slot, wake, [FIRST_SILENCE, SILENCE]);
        let err = process.stderr.and_then(|r| r.recv().ok()).unwrap_or_default();
        let (code, failure) = running.map(|r| r.exit(&err)).unwrap_or_default();
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if silent {
            set_state(State::Failed(RemoteError::Other(STOPPED_ANSWERING.into()).into()));
        } else if failure == Some(RemoteError::NeedsLogin) {
            set_state(State::Failed(RemoteError::NeedsLogin.into()));
        } else if code == Some(NEEDS_INSTALL) && !matches!(transport, Transport::Local) {
            match install(|script, stdin| run(transport, script, stdin), HostInfo::parse(&check)) {
                Ok(info) => {
                    if let Ok(mut s) = snapshot.lock() {
                        s.shim = info.shim;
                    }
                    // Straight back to watching, now that it's there.
                    retry.reset();
                    continue;
                }
                Err(e) => {
                    let wait = if matches!(e, HostError::Unsupported(_)) { RETRY_MAX * 5 } else { retry.wait() };
                    set_state(State::Failed(e));
                    sleep(stop, wait);
                    retry.grow();
                    continue;
                }
            }
        } else {
            set_state(State::Failed(RemoteError::Other(last_line(&err).unwrap_or_else(|| "connection lost".into())).into()));
        }
        sleep(stop, retry.ended(lines > 0));
    }
}

/// What a watch that went quiet says, until it hears from the host again.
const STOPPED_ANSWERING: &str = "the host stopped answering";

/// How one run of the watch's script went (see [`read`]).
pub(super) struct Run {
    /// How many of its lines were the watch's.
    pub(super) lines: usize,
    /// The lines that weren't (`shim on` ahead of it, or the install check).
    pub(super) check: String,
    /// The script, taken back out of the slot.
    pub(super) running: Option<Running>,
    /// It went quiet for longer than it's allowed to, and was ended for it.
    pub(super) silent: bool,
}

/// Read one run of the watch's script into `snapshot`, until it ends, the [`Watch`] is
/// dropped, or nothing comes for `quiet[0]` (before the first line) or `quiet[1]` (after
/// it): `slot` holds the script meanwhile, which [`Watch`]'s `Drop` ends (and so this read,
/// which would otherwise wait for a line that may never come), and so does going quiet. The
/// lines are read on a thread of their own, so waiting for one has a deadline and costs
/// nothing: the thread sleeps in the read, this one in the wait. Blank lines are
/// `nex-host watch` saying it's still there; only the others wake the window.
#[allow(clippy::too_many_arguments)]
pub(super) fn read(
    stdout: Box<dyn Read + Send>,
    running: Running,
    snapshot: &Mutex<Snapshot>,
    stop: &AtomicBool,
    slot: &Mutex<Option<Running>>,
    wake: &dyn Fn(),
    quiet: [Duration; 2],
) -> Run {
    {
        let mut s = slot.locked();
        *s = Some(running);
        // Dropped before the script was there to end: end it here.
        if stop.load(Ordering::Relaxed)
            && let Some(r) = s.as_mut()
        {
            r.end();
        }
    }
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new().name("nex-host-watch-read".into()).spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut lines = 0;
    let mut heard = false;
    let mut silent = false;
    let mut check = String::new();
    loop {
        let line = match rx.recv_timeout(quiet[usize::from(heard)]) {
            Ok(line) => line,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // The connection is gone without saying so: end the script, which ends the
                // read on the other thread.
                silent = true;
                if let Some(r) = slot.locked().as_mut() {
                    r.end();
                }
                break;
            }
        };
        heard = true;
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if line.trim().is_empty() {
            continue;
        }
        let Ok(r) = serde_json::from_str::<Response>(&line) else {
            if let Some(shim) = HostInfo::parse(&line).shim
                && let Ok(mut s) = snapshot.lock()
            {
                s.shim = Some(shim);
            }
            check.push_str(&line);
            check.push('\n');
            continue;
        };
        lines += 1;
        apply_response(snapshot, r);
        wake();
    }
    Run { lines, check, running: slot.locked().take(), silent }
}

/// The watch, on a host the window is connected to itself. An `sh` script (`exec`, `$HOME`):
/// it runs under `sh` like every script (see `Client::exec_sh`).
pub(super) const DIRECT_WATCH: &str = "exec \"$HOME/.nex/bin/nex-host\" watch";

/// Sleep `d`, waking early when told to stop.
fn sleep(stop: &AtomicBool, d: Duration) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(200));
    }
}
