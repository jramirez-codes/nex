//! One agent the daemon holds: its program in a pty of its own, and an `alacritty_terminal`
//! screen fed with everything it prints, so a pane attaching later sees what it would have
//! seen. At most one pane is attached at a time; output goes to it as it comes.
//!
//! An agent can be put to sleep (see `sleep.rs`): its program is ended, but the agent stays,
//! with its screen, until [`Agent::wake`] starts its program again, resuming its conversation,
//! in a new pty. So the program and its pty are the parts of an agent that can change.
//!
//! ```text
//! agent/
//!   mod.rs    this file: what an agent is; starting its program, reading it, ending it
//!   sleep.rs  putting it to sleep and waking it
//!   limit.rs  the usage limits it has been stopped by
//!   pane.rs   the pane attached to it: attaching, keys, size
//!   typer.rs  messages typed in, and its screen as text
//! ```

mod limit;
mod pane;
mod sleep;
mod typer;

pub use limit::Held;
use limit::Limits;
pub use sleep::Rest;
use sleep::WAKE_GRACE;

use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

use nex_host::clis;
use nex_host::program_status::{ProgramStatus, osc::OscScanner};
use nex_host::proto;
use nex_host::tree::Below;

use crate::daemon::{log, pty};
use crate::util::{Locked, now_ms};

/// Lines of scrollback kept for a pane that attaches later.
const HISTORY: usize = 10_000;

/// How long `kill` waits after SIGHUP before SIGKILL.
const KILL_GRACE: Duration = Duration::from_secs(3);

/// What a pane's connection is sent.
pub enum Out {
    Bytes(Vec<u8>),
    /// A last line to show, then the connection closes.
    Close(String),
}

/// The pane attached to an agent.
struct Client {
    token: u64,
    tx: pty::Writer,
}

/// Title and bell, as the screen reports them while it parses output, and what the program
/// says it's doing.
#[derive(Default)]
struct Meta {
    title: Option<String>,
    bell: bool,
    program: ProgramStatus,
}

/// Hears what the screen wants while it parses: the title, the bell, and answers to the
/// program's questions (cursor position, device attributes). While a pane is attached its
/// own terminal answers those, so they're only sent when nobody is.
struct Listener {
    meta: Arc<Mutex<Meta>>,
    attached: Arc<AtomicBool>,
    pty: PtySlot,
}

/// What happens once an agent's program has ended for good.
type OnEnd = Box<dyn Fn(&Arc<Agent>) + Send + Sync>;

/// The pty's master side, for keys and resizes: replaced when the agent wakes.
type PtySlot = Arc<Mutex<Arc<File>>>;

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Title(t) => self.meta.locked().title = Some(t),
            Event::ResetTitle => self.meta.locked().title = None,
            Event::Bell if !self.attached.load(Ordering::Relaxed) => self.meta.locked().bell = true,
            Event::PtyWrite(s) if !self.attached.load(Ordering::Relaxed) => {
                let pty = self.pty.locked().clone();
                let _ = (&*pty).write_all(s.as_bytes());
            }
            _ => {}
        }
    }
}

struct Screen {
    term: Term<Listener>,
    parser: Processor<StdSyncHandler>,
    cols: u16,
    rows: u16,
}

/// Everything that changes, behind one lock so output and attaching don't interleave.
struct Inner {
    screen: Screen,
    /// Finds what its program says of itself in its output.
    osc: OscScanner,
    child: Option<Child>,
    client: Option<Client>,
    exit: Option<i32>,
    phase: Phase,
    /// Its screen as it was before it last woke, and whether waking failed (it ended at once
    /// and has exited): then that's the screen its end is reported with, not `waking…`.
    before_wake: Option<String>,
    failed_wake: bool,
    /// Which of its programs runs now, counted from 0: the thread reading an earlier one's
    /// pty (one whose terminal something outside it still holds open) is ignored.
    run: u64,
    /// Set when it wakes, for as long as [`WAKE_GRACE`]: the command to try next if this
    /// one ends at once (`None`: nothing else to try).
    wake: Option<(Instant, Option<Vec<String>>)>,
}

/// Whether its program runs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Awake,
    /// Asked to end so the agent can sleep: it sleeps once it has.
    Dozing(Rest),
    /// Its program has ended, and [`Agent::wake`] starts it again.
    Asleep(Rest),
}

pub struct Agent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub cwd: String,
    /// What it was started with (waking runs its resumed form).
    pub argv: Vec<String>,
    /// Its program's pid (the one it runs now, or ran last).
    pid: AtomicU32,
    pub started: u64,
    /// When its program last started (unix ms): `started`, until it wakes.
    launched: AtomicU64,
    /// The environment it runs with (`None`: under the login shell), to wake it in.
    env: Option<Vec<(String, String)>>,
    /// Where its CLI keeps its files, when not where the CLI says (for tests).
    pub(super) cli_home: Option<PathBuf>,
    pty: PtySlot,
    meta: Arc<Mutex<Meta>>,
    pub(super) attached: Arc<AtomicBool>,
    pub(super) last_output: AtomicU64,
    pub(super) last_input: AtomicU64,
    /// `kill` was asked for: forget the session once it ends.
    pub killed: AtomicBool,
    /// When it ended (unix ms), for exited sessions to expire.
    pub ended_at: AtomicU64,
    /// The agent that spawned it, and what for.
    pub parent: Option<String>,
    pub role: Option<String>,
    /// When it was last sent a message (unix ms).
    pub last_message: AtomicU64,
    /// Messages to type in, one after another (see [`Agent::type_in`]).
    typer: Sender<typer::Typed>,
    /// Messages handed to the typer and not yet typed in: it doesn't sleep while there are.
    typing: Arc<AtomicUsize>,
    /// It has just woken: messages wait until it's idle (see `mail::can_take`).
    pub waking: AtomicBool,
    /// A wake is under way (see `sleep::rouse`).
    pub rousing: AtomicBool,
    /// Since when (unix ms) it has been idle with nothing attached and no work running, as
    /// `sleep::check` sees it; 0 when it isn't.
    pub idle_since: AtomicU64,
    /// The usage limits it has been stopped by (see `limit.rs`).
    limits: Mutex<Limits>,
    /// What happens once its program has ended for good (not to sleep).
    on_end: OnEnd,
    /// Its exit code has been set (see [`Agent::exited`]): read without the `inner` lock.
    exited: AtomicBool,
    /// Its last probe, shared by everything that asks for its session (see `status.rs`).
    pub(super) probe: crate::daemon::status::ProbeCache,
    /// The name its CLI last gave it, which it keeps while asleep (see `status.rs`).
    pub(super) cli_name: Mutex<crate::daemon::status::CliName>,
    inner: Mutex<Inner>,
}

/// What to start.
pub struct Spec {
    pub argv: Vec<String>,
    pub kind: Option<String>,
    pub name: Option<String>,
    pub cwd: PathBuf,
    pub cols: u16,
    pub rows: u16,
    /// Run with exactly this environment, rather than under the login shell.
    pub env: Option<Vec<(String, String)>>,
    pub parent: Option<String>,
    pub role: Option<String>,
    /// Where its CLI keeps its files, when not where the CLI says (for tests).
    pub cli_home: Option<PathBuf>,
}

impl Agent {
    /// Start `spec` in a new pty, and a thread reading its output for as long as it runs.
    /// `on_end` runs on that thread once it has ended (going to sleep isn't ending).
    pub fn spawn(id: String, spec: Spec, on_end: impl Fn(&Arc<Agent>) + Send + Sync + 'static) -> io::Result<Arc<Agent>> {
        let (kind, cwd, name) = start_of(&spec);
        let (cols, rows) = (spec.cols.max(2), spec.rows.max(1));

        let (master, child) = pty::spawn_in_pty(&spec.argv, spec.env.as_deref(), &cwd, cols, rows, pty::agent_env(&id, &name))?;
        let pid = child.id();
        let pty: PtySlot = Arc::new(Mutex::new(Arc::new(master)));
        let meta = Arc::new(Mutex::new(Meta::default()));
        let attached = Arc::new(AtomicBool::new(false));
        let listener = Listener { meta: meta.clone(), attached: attached.clone(), pty: pty.clone() };
        let config = term::Config { scrolling_history: HISTORY, kitty_keyboard: true, ..Default::default() };
        let term = Term::new(config, &TermSize::new(cols as usize, rows as usize), listener);
        let now = now_ms();
        let (typer, typed) = mpsc::channel();
        let agent = Arc::new(Agent {
            id,
            kind,
            name,
            cwd: cwd.to_string_lossy().into_owned(),
            argv: spec.argv,
            pid: AtomicU32::new(pid),
            started: now,
            launched: AtomicU64::new(now),
            env: spec.env,
            cli_home: spec.cli_home,
            pty,
            meta,
            attached,
            last_output: AtomicU64::new(now),
            last_input: AtomicU64::new(0),
            killed: AtomicBool::new(false),
            ended_at: AtomicU64::new(0),
            parent: spec.parent,
            role: spec.role,
            last_message: AtomicU64::new(0),
            typer,
            typing: Arc::new(AtomicUsize::new(0)),
            waking: AtomicBool::new(false),
            rousing: AtomicBool::new(false),
            idle_since: AtomicU64::new(0),
            limits: Mutex::new(Limits::default()),
            on_end: Box::new(on_end),
            exited: AtomicBool::new(false),
            probe: Mutex::new(None),
            cli_name: Mutex::default(),
            inner: Mutex::new(Inner {
                screen: Screen { term, parser: Processor::new(), cols, rows },
                osc: OscScanner::default(),
                child: Some(child),
                client: None,
                exit: None,
                phase: Phase::Awake,
                before_wake: None,
                failed_wake: false,
                run: 0,
                wake: None,
            }),
        });

        agent.start_typer(typed)?;

        agent.read_output(0)?;
        Ok(agent)
    }

    /// A thread reading the output of its program `run` (see [`Inner::run`]) for as long as
    /// it runs, then seeing to its end.
    fn read_output(self: &Arc<Self>, run: u64) -> io::Result<()> {
        let reader = self.clone();
        let mut out = self.pty().try_clone()?;
        std::thread::Builder::new().name(format!("agent-{}", self.id)).spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                match out.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => reader.output(run, &buf[..n]),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    // EIO: every process holding the pty's other side has closed it.
                    Err(_) => break,
                }
            }
            if reader.end(run) {
                (reader.on_end)(&reader);
            }
        })?;
        Ok(())
    }

    /// Its program's pid: the one it runs now, or ran last.
    pub fn pid(&self) -> u32 {
        self.pid.load(Ordering::Relaxed)
    }

    /// When its program last started (unix ms).
    pub fn launched(&self) -> u64 {
        self.launched.load(Ordering::Relaxed)
    }

    pub(super) fn pty(&self) -> Arc<File> {
        self.pty.locked().clone()
    }

    /// Run `argv` as its program, in a new pty the size of its screen.
    fn run_locked(self: &Arc<Self>, inner: &mut Inner, argv: &[String]) -> io::Result<()> {
        let (cols, rows) = (inner.screen.cols, inner.screen.rows);
        let (master, child) = pty::spawn_in_pty(argv, self.env.as_deref(), Path::new(&self.cwd), cols, rows, pty::agent_env(&self.id, &self.name))?;
        // The last program's title and bell aren't this one's: an idle-marked title would
        // say it's idle while it's still loading.
        *self.meta.locked() = Meta::default();
        inner.osc = OscScanner::default();
        self.pid.store(child.id(), Ordering::Relaxed);
        self.launched.store(now_ms(), Ordering::Relaxed);
        self.last_output.store(now_ms(), Ordering::Relaxed);
        *self.pty.locked() = Arc::new(master);
        inner.child = Some(child);
        inner.run += 1;
        self.read_output(inner.run)
    }

    fn output(&self, run: u64, bytes: &[u8]) {
        let mut inner = self.inner.locked();
        if inner.run != run {
            return;
        }
        let Inner { screen, osc, client, .. } = &mut *inner;
        screen.parser.advance(&mut screen.term, bytes);
        osc.feed(bytes, |body| self.meta.locked().program.osc(body, || self.foreground()));
        if let Some(c) = client
            && c.tx.send(Out::Bytes(bytes.to_vec())).is_err()
        {
            *client = None;
            self.attached.store(false, Ordering::Relaxed);
        }
        self.last_output.store(now_ms(), Ordering::Relaxed);
    }

    /// Its output has ended: wait for the program, then (unless it was going to sleep, or
    /// a wake can try again) tell the attached pane. Whether it has ended for good.
    fn end(self: &Arc<Self>, run: u64) -> bool {
        let mut inner = self.inner.locked();
        // An earlier program's: it was seen to already.
        if inner.run != run {
            return false;
        }
        let code = inner.child.take().and_then(|mut c| c.wait().ok()).map(|s| s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)));
        let code = code.unwrap_or(-1);
        let killed = self.killed.load(Ordering::Relaxed);
        if matches!(inner.phase, Phase::Dozing(_)) && !killed {
            self.fall_asleep(&mut inner, "");
            return false;
        }
        inner.phase = Phase::Awake;
        // Woken, and it ended at once: it didn't resume. Try the next way, if there is one.
        if let Some((at, next)) = inner.wake.take()
            && at.elapsed() < WAKE_GRACE
            && !killed
        {
            match next {
                Some(argv) => {
                    log(&format!("{} ({}) didn't resume (code {code}): trying {}", self.name, self.id, argv.join(" ")));
                    match self.run_locked(&mut inner, &argv) {
                        Ok(()) => {
                            inner.wake = Some((Instant::now(), None));
                            return false;
                        }
                        Err(e) => log(&format!("{} ({}) couldn't start: {e}", self.name, self.id)),
                    }
                }
                None => log(&format!("{} ({}) couldn't be woken (code {code}): it has exited", self.name, self.id)),
            }
            inner.failed_wake = true;
        }
        self.finish(&mut inner, code);
        true
    }

    /// Its program has ended for good, with `code`: tell the attached pane. (`on_end` is the
    /// caller's to run, with the lock let go.)
    fn finish(&self, inner: &mut Inner, code: i32) {
        inner.phase = Phase::Awake;
        inner.exit = Some(code);
        self.exited.store(true, Ordering::Release);
        if let Some(c) = inner.client.take() {
            let _ = c.tx.send(Out::Close(format!("[{} exited{}]", self.kind, if code == 0 { String::new() } else { format!(" with code {code}") })));
        }
        self.attached.store(false, Ordering::Relaxed);
        self.ended_at.store(now_ms(), Ordering::Relaxed);
    }

    pub fn exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    /// Its title and whether it rang the bell unattended.
    pub(super) fn title_and_bell(&self) -> (Option<String>, bool) {
        let m = self.meta.locked();
        (m.title.clone(), m.bell)
    }

    /// Its terminal's foreground process group.
    fn foreground(&self) -> Option<u32> {
        nex_host::sys::foreground_group(self.pty().as_raw_fd())
    }

    /// What `cli`, running in it, says of itself (see [`ProgramStatus::report`]).
    pub fn said(&self, cli: clis::Cli) -> Option<proto::Claude> {
        let foreground = self.foreground();
        // In a shell, the command line is the one typed there.
        let typed = (self.kind == proto::SHELL_KIND).then(|| pty::foreground(&self.pty(), self.pid())).flatten();
        let argv = typed.as_ref().map_or(&self.argv, |(_, argv)| argv);
        self.meta.locked().program.report(cli, foreground, argv)
    }

    /// Whether its program says it may be waiting for the user's answer (see
    /// [`ProgramStatus::asking`]); most don't say.
    pub fn asking(&self) -> bool {
        let foreground = self.foreground();
        self.meta.locked().program.asking(foreground)
    }

    /// Whether its program has said anything it does once it is up.
    pub fn up(&self) -> bool {
        let foreground = self.foreground();
        self.meta.locked().program.up(foreground)
    }

    /// Hang up on its program (its whole process group) and everything it started, in
    /// whatever session, then kill what is still there after a grace period.
    pub fn kill(self: &Arc<Self>) {
        self.killed.store(true, Ordering::Relaxed);
        // Asleep: there's no program to end, only the agent.
        {
            let mut inner = self.inner.locked();
            if matches!(inner.phase, Phase::Asleep(_)) && inner.exit.is_none() {
                inner.phase = Phase::Awake;
                inner.exit = Some(128 + libc::SIGHUP);
                self.exited.store(true, Ordering::Release);
                self.ended_at.store(now_ms(), Ordering::Relaxed);
                drop(inner);
                (self.on_end)(self);
                return;
            }
        }
        // Ended and waited for: its pid may be another process's by now.
        if self.exited() {
            return;
        }
        let pgid = self.pid() as i32;
        // Looked up first: once the program ends its children can't be found.
        let below = Below::of(self.pid());
        nex_host::sys::kill_group(pgid, libc::SIGHUP);
        below.signal(libc::SIGHUP);
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(KILL_GRACE);
            // What was started since the hangup, found before its parents are killed.
            let since = below.again();
            if !me.exited() {
                let own = Below::of(pgid as u32);
                nex_host::sys::kill_group(pgid, libc::SIGKILL);
                own.signal(libc::SIGKILL);
            }
            below.signal(libc::SIGKILL);
            since.signal(libc::SIGKILL);
        });
    }
}

/// The kind, folder and name an agent started from `spec` gets.
fn start_of(spec: &Spec) -> (String, PathBuf, String) {
    // No command: the login shell itself.
    let base = match spec.argv.first() {
        Some(program) => program.rsplit('/').next().unwrap_or(program).to_string(),
        None => proto::SHELL_KIND.to_string(),
    };
    let kind = spec.kind.clone().unwrap_or_else(|| detect_kind(&spec.argv).unwrap_or(&base).to_string());
    let cwd = if spec.cwd.is_dir() { spec.cwd.clone() } else { PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/".into())) };
    let name = spec
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| kind.clone()));
    (kind, cwd, name)
}

/// The agent CLI's kind (`claude`, `codex`), when `argv` runs one (directly or under node /
/// bun). See [`clis::detect`].
pub fn detect_kind(argv: &[String]) -> Option<&'static str> {
    clis::detect(argv).map(|c| c.kind())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn knows_claude_and_codex() {
        assert_eq!(detect_kind(&v(&["claude", "--model", "opus"])), Some("claude"));
        assert_eq!(detect_kind(&v(&["/home/u/.local/bin/claude"])), Some("claude"));
        assert_eq!(detect_kind(&v(&["node", "/usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"])), Some("claude"));
        assert_eq!(detect_kind(&v(&["codex"])), Some("codex"));
        assert_eq!(detect_kind(&v(&["bun", "/x/@openai/codex/bin/codex.js"])), Some("codex"));
        assert_eq!(detect_kind(&v(&["vim"])), None);
    }
}
