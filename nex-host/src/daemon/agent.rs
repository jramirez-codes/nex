//! One agent the daemon holds: its program in a pty of its own, and an `alacritty_terminal`
//! screen fed with everything it prints, so a pane attaching later sees what it would have
//! seen. At most one pane is attached at a time; output goes to it as it comes.
//!
//! An agent can be put to sleep (see `sleep.rs`): its program is ended, but the agent stays,
//! with its screen, until [`Agent::wake`] starts its program again, resuming its conversation,
//! in a new pty. So the program and its pty are the parts of an agent that can change.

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
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

use nex_host::clis::{self, Running};
use nex_host::proto::{self, Session, Status};

use crate::daemon::{log, pty, redraw};
use crate::util::{Locked, now_ms};

/// Lines of scrollback kept for a pane that attaches later.
const HISTORY: usize = 10_000;
/// How long `kill` waits after SIGHUP before SIGKILL.
const KILL_GRACE: Duration = Duration::from_secs(3);
/// How long going to sleep waits after SIGTERM before SIGKILL.
const SLEEP_GRACE: Duration = Duration::from_secs(5);
/// How many lines of its screen from before it woke are kept (see [`Agent::last_words`]).
const BEFORE_WAKE_LINES: usize = 40;
/// How long after waking messages wait for it to get back to idle, at most.
const WAKE_SETTLE: Duration = Duration::from_secs(60);
/// How long after SIGKILL a program going to sleep is waited for, and how often it's looked
/// for meanwhile.
const DOZE_REAP: Duration = Duration::from_secs(5);
const DOZE_POLL: Duration = Duration::from_millis(100);
/// A woken program that ends sooner than this didn't resume (no such conversation, …).
const WAKE_GRACE: Duration = Duration::from_secs(5);
/// What a pane that fell behind is reset with, after [`proto::RESET_MODES`], before its
/// screen is drawn again: the scroll region, insert mode off, wrap on, origin mode off, and
/// the G0/G1 character sets back to ASCII with G0 in use (the dropped output may have left
/// it in DEC line drawing, which would draw letters as box pieces). `redraw::screen` only
/// ever turns these the other way, and `RESET_MODES` leaves them.
const RESYNC_MODES: &str = "\x1b[r\x1b[4l\x1b[?7h\x1b[?6l\x1b(B\x1b)B\x0f";

/// What a woken agent's screen says until its program draws.
const WAKING: &[u8] = "\x1b[2J\x1b[H\r\n  waking\u{2026}\r\n".as_bytes();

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

/// Title and bell, as the screen reports them while it parses output.
#[derive(Default)]
struct Meta {
    title: Option<String>,
    bell: bool,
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

/// What a sleeping agent wakes with: its conversation, and the command that resumes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rest {
    pub session_id: Option<String>,
    pub argv: Vec<String>,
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
    cli_home: Option<PathBuf>,
    pty: PtySlot,
    meta: Arc<Mutex<Meta>>,
    attached: Arc<AtomicBool>,
    last_output: AtomicU64,
    last_input: AtomicU64,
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
    typer: Sender<String>,
    /// Messages handed to the typer and not yet typed in: it doesn't sleep while there are.
    typing: Arc<AtomicUsize>,
    /// It has just woken: messages wait until it's idle (see `mail::can_take`).
    pub waking: AtomicBool,
    /// A wake is under way (see `sleep::rouse`).
    pub rousing: AtomicBool,
    /// Since when (unix ms) it has been idle with nothing attached and no work running, as
    /// `sleep::check` sees it; 0 when it isn't.
    pub idle_since: AtomicU64,
    /// What happens once its program has ended for good (not to sleep).
    on_end: OnEnd,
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
        let (typer, typed) = mpsc::channel::<String>();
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
            on_end: Box::new(on_end),
            inner: Mutex::new(Inner {
                screen: Screen { term, parser: Processor::new(), cols, rows },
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

        // Typing messages in: each one a paste, then Enter a moment later (straight after it,
        // TUIs such as Codex take the Enter as part of the paste), then a pause so the next
        // one is a turn of its own.
        let weak = Arc::downgrade(&agent);
        let typing = agent.typing.clone();
        std::thread::Builder::new().name(format!("typer-{}", agent.id)).spawn(move || {
            for text in typed {
                let Some(agent) = weak.upgrade() else { break };
                if agent.exited() {
                    break;
                }
                let bracketed = agent.inner.locked().screen.term.mode().contains(term::TermMode::BRACKETED_PASTE);
                let _ = (&*agent.pty()).write_all(&proto::paste(&text, bracketed));
                drop(agent);
                std::thread::sleep(Duration::from_millis(200));
                let Some(agent) = weak.upgrade() else { break };
                let _ = (&*agent.pty()).write_all(b"\r");
                drop(agent);
                std::thread::sleep(Duration::from_millis(300));
                typing.fetch_sub(1, Ordering::Relaxed);
            }
        })?;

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

    fn pty(&self) -> Arc<File> {
        self.pty.locked().clone()
    }

    /// Run `argv` as its program, in a new pty the size of its screen.
    fn run_locked(self: &Arc<Self>, inner: &mut Inner, argv: &[String]) -> io::Result<()> {
        let (cols, rows) = (inner.screen.cols, inner.screen.rows);
        let (master, child) = pty::spawn_in_pty(argv, self.env.as_deref(), Path::new(&self.cwd), cols, rows, pty::agent_env(&self.id, &self.name))?;
        // The last program's title and bell aren't this one's: an idle-marked title would
        // say it's idle while it's still loading.
        *self.meta.locked() = Meta::default();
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
        let Inner { screen, client, .. } = &mut *inner;
        screen.parser.advance(&mut screen.term, bytes);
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
        if let Some(c) = inner.client.take() {
            let _ = c.tx.send(Out::Close(format!("[{} exited{}]", self.kind, if code == 0 { String::new() } else { format!(" with code {code}") })));
        }
        self.attached.store(false, Ordering::Relaxed);
        self.ended_at.store(now_ms(), Ordering::Relaxed);
    }

    /// Its program, asked to end so it can sleep, has: it's asleep.
    fn fall_asleep(&self, inner: &mut Inner, how: &str) {
        let Phase::Dozing(rest) = &inner.phase else { return };
        inner.phase = Phase::Asleep(rest.clone());
        if let Some(c) = inner.client.take() {
            let _ = c.tx.send(Out::Close(format!("[{} is asleep]", self.kind)));
        }
        self.attached.store(false, Ordering::Relaxed);
        log(&format!("{} ({}) is asleep{how}", self.name, self.id));
    }

    pub fn exited(&self) -> bool {
        self.inner.locked().exit.is_some()
    }

    /// Whether it's asleep, or on its way there: its program isn't taking anything in.
    pub fn resting(&self) -> bool {
        !matches!(self.inner.locked().phase, Phase::Awake)
    }

    /// What it would wake with if it slept now, for a CLI that can resume a conversation
    /// with every setting it was started with: the conversation its session file names, and
    /// its command line rewritten to resume it.
    pub fn rest(&self, now: u64) -> Option<Rest> {
        let cli = clis::by_kind(&self.kind)?;
        let session_id = self.session(now).claude.and_then(|c| c.session_id);
        let argv = cli.resume_all(&self.argv, session_id.as_deref())?;
        Some(Rest { session_id, argv })
    }

    /// Put it to sleep with `rest`, if nothing is attached and no message is on its way in:
    /// end its program (SIGTERM, then SIGKILL if it lingers). Whether it was put to sleep.
    pub fn doze(self: &Arc<Self>, rest: Rest) -> bool {
        let mut inner = self.inner.locked();
        if inner.exit.is_some()
            || inner.phase != Phase::Awake
            || inner.client.is_some()
            || inner.child.is_none()
            || self.typing.load(Ordering::Relaxed) > 0
        {
            return false;
        }
        log(&format!("{} ({}) going to sleep; it wakes with {}", self.name, self.id, rest.argv.join(" ")));
        inner.phase = Phase::Dozing(rest);
        let pgid = self.pid() as i32;
        let run = inner.run;
        drop(inner);
        unsafe { libc::kill(-pgid, libc::SIGTERM) };
        let me = self.clone();
        std::thread::spawn(move || {
            let dozing = |inner: &Inner| matches!(inner.phase, Phase::Dozing(_)) && inner.run == run && inner.child.is_some();
            std::thread::sleep(SLEEP_GRACE);
            if !dozing(&me.inner.locked()) {
                return;
            }
            unsafe { libc::kill(-pgid, libc::SIGKILL) };
            // Its pty's other side may stay open (a process outside its group holds it), so
            // its output never ends: once the program itself has, it's asleep regardless.
            let reaping = Instant::now();
            let (mut inner, status) = loop {
                std::thread::sleep(DOZE_POLL);
                let mut inner = me.inner.locked();
                if !dozing(&inner) {
                    return;
                }
                match inner.child.as_mut().map(|c| c.try_wait()) {
                    Some(Ok(Some(status))) => break (inner, status),
                    Some(Ok(None)) if reaping.elapsed() < DOZE_REAP => {}
                    _ => {
                        log(&format!("{} ({}) hasn't ended after SIGKILL", me.name, me.id));
                        return;
                    }
                }
            };
            inner.child = None;
            // The thread still reading that pty is ignored from now on.
            inner.run += 1;
            // Killed meanwhile: it has ended, not gone to sleep.
            if me.killed.load(Ordering::Relaxed) {
                me.finish(&mut inner, status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)));
                drop(inner);
                (me.on_end)(&me);
            } else {
                me.fall_asleep(&mut inner, " (its terminal is still held open)");
            }
        });
        true
    }

    /// Wake it, if it's asleep (waiting for it to get there if it's on its way): start its
    /// program again, resuming its conversation, in a new pty; if that ends at once, with
    /// `--continue` (its folder's latest conversation) instead; if that does too, it has
    /// exited. An error when it has exited, or can't be started.
    pub fn wake(self: &Arc<Self>) -> io::Result<()> {
        let waited = Instant::now();
        loop {
            let mut inner = self.inner.locked();
            let rest = match &inner.phase {
                Phase::Awake if inner.exit.is_some() => return Err(io::Error::other("it has exited")),
                Phase::Awake => return Ok(()),
                Phase::Dozing(_) => {
                    drop(inner);
                    if waited.elapsed() > SLEEP_GRACE * 2 {
                        return Err(io::Error::other("it hasn't finished going to sleep"));
                    }
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
                Phase::Asleep(rest) => rest.clone(),
            };
            log(&format!("{} ({}) waking: {}", self.name, self.id, rest.argv.join(" ")));
            inner.phase = Phase::Awake;
            // What it showed before, for a report that it couldn't be woken.
            inner.before_wake = Some(screen_text(&inner.screen.term, BEFORE_WAKE_LINES));
            inner.failed_wake = false;
            // A new program: none of the last one's modes (alternate screen, bracketed paste,
            // mouse…), and a clean screen saying so until it draws.
            let Screen { term, parser, .. } = &mut inner.screen;
            parser.advance(term, proto::RESET_MODES.as_bytes());
            parser.advance(term, WAKING);
            self.idle_since.store(0, Ordering::Relaxed);
            self.waking.store(true, Ordering::Relaxed);
            let next = continue_argv(&rest.argv);
            let mut tries = std::iter::once(rest.argv.clone()).chain(next);
            let mut failed = None;
            while let Some(argv) = tries.next() {
                match self.run_locked(&mut inner, &argv) {
                    Ok(()) => {
                        inner.wake = Some((Instant::now(), tries.next()));
                        return Ok(());
                    }
                    Err(e) => {
                        log(&format!("{} ({}) couldn't start {}: {e}", self.name, self.id, argv.join(" ")));
                        failed = Some(e);
                    }
                }
            }
            // Nothing would start: it has exited.
            inner.failed_wake = true;
            self.finish(&mut inner, -1);
            drop(inner);
            (self.on_end)(self);
            return Err(failed.unwrap_or_else(|| io::Error::other("it couldn't be started")));
        }
    }

    /// Show this agent on a pane's connection, `cols` by `rows`: the pane it was on (if any)
    /// is let go, `ack` (the reply to the pane's request) is sent, the screen is resized to
    /// fit and sent, then output flows. Returns the token that identifies this attachment,
    /// or `None` (with nothing sent) if the agent has ended.
    ///
    /// `ack` goes out under the same lock as the takeover, so once a pane has its reply it
    /// is the one attached: a pane attaching after it takes over from it, never the reverse.
    pub fn attach(self: &Arc<Self>, tx: &pty::Writer, ack: Vec<u8>, token: u64, cols: u16, rows: u16) -> Option<u64> {
        let mut inner = self.inner.locked();
        if inner.exit.is_some() || inner.phase != Phase::Awake {
            return None;
        }
        self.idle_since.store(0, Ordering::Relaxed);
        if let Some(old) = inner.client.take() {
            let _ = old.tx.send(Out::Close("[attached in another pane]".into()));
        }
        let _ = tx.send(Out::Bytes(ack));
        self.resize_locked(&mut inner, cols, rows);
        let title = self.meta.locked().title.clone();
        let _ = tx.send(Out::Bytes(redraw::screen(&inner.screen.term, title.as_deref())));
        let me = Arc::downgrade(self);
        tx.on_resync(move || me.upgrade()?.resync(token));
        inner.client = Some(Client { token, tx: tx.clone() });
        self.attached.store(true, Ordering::Relaxed);
        self.meta.locked().bell = false;
        Some(token)
    }

    /// What the pane attached with `token` is sent once it has caught up after its output was
    /// dropped (see [`pty::Writer`]): modes reset (the dropped output may have turned some
    /// off) and the scroll region, then the whole screen. `None` if it isn't attached any more.
    fn resync(&self, token: u64) -> Option<Vec<u8>> {
        let inner = self.inner.locked();
        let c = inner.client.as_ref().filter(|c| c.token == token)?;
        // Under the lock, so output queued after this goes out after it.
        c.tx.caught_up();
        let title = self.meta.locked().title.clone();
        let mut out = format!("{}{RESYNC_MODES}", proto::RESET_MODES).into_bytes();
        out.extend(redraw::screen(&inner.screen.term, title.as_deref()));
        Some(out)
    }

    /// Let go of the pane attached with `token`, if it still is.
    pub fn detach(&self, token: u64) {
        let mut inner = self.inner.locked();
        if inner.client.as_ref().is_some_and(|c| c.token == token) {
            inner.client = None;
            self.attached.store(false, Ordering::Relaxed);
            self.idle_since.store(0, Ordering::Relaxed);
        }
    }

    /// Keys from the pane attached with `token` (a pane that has been taken over is ignored).
    pub fn input(&self, token: u64, bytes: &[u8]) {
        if !self.is_current(token) {
            return;
        }
        let _ = (&*self.pty()).write_all(bytes);
        self.last_input.store(now_ms(), Ordering::Relaxed);
        self.idle_since.store(0, Ordering::Relaxed);
    }

    /// Type `text` in as a message, whoever is attached (it's queued behind any before it).
    /// It doesn't count as the user typing. While it's asleep (or going to sleep) nothing
    /// can be typed in: `text` is handed back.
    pub fn type_in(&self, text: String) -> Result<(), String> {
        {
            let inner = self.inner.locked();
            if inner.phase != Phase::Awake {
                return Err(text);
            }
            // Counted under the lock `doze` checks it under: it never sleeps on a message.
            self.typing.fetch_add(1, Ordering::Relaxed);
        }
        if let Err(e) = self.typer.send(text) {
            self.typing.fetch_sub(1, Ordering::Relaxed);
            return Err(e.0);
        }
        self.last_message.store(now_ms(), Ordering::Relaxed);
        // A message answered quickly mustn't leave it counted idle from before.
        self.idle_since.store(0, Ordering::Relaxed);
        Ok(())
    }

    /// Its last `lines` lines (scrollback included) as plain text, wrapped lines joined and
    /// trailing blank lines left off.
    pub fn text(&self, lines: usize) -> String {
        screen_text(&self.inner.locked().screen.term, lines)
    }

    /// What its end is reported with: its last `lines` lines, or, when it ended because it
    /// couldn't be woken, those from before it woke.
    pub fn last_words(&self, lines: usize) -> String {
        let inner = self.inner.locked();
        match (&inner.before_wake, inner.failed_wake) {
            (Some(before), true) => {
                let all: Vec<&str> = before.lines().collect();
                all[all.len().saturating_sub(lines)..].join("\n")
            }
            _ => screen_text(&inner.screen.term, lines),
        }
    }

    /// Whether messages wait because it has just woken: until it's back to idle as its own
    /// session file says (`s`, its session at `now`: a resumed conversation loading has
    /// none yet), for up to [`WAKE_SETTLE`] after it started.
    pub fn settling(&self, s: &Session, now: u64) -> bool {
        if !self.waking.load(Ordering::Relaxed) {
            return false;
        }
        let idle = s.status == Status::Idle && s.claude.as_ref().is_some_and(|c| c.status.is_some());
        if idle || now.saturating_sub(self.launched()) >= WAKE_SETTLE.as_millis() as u64 {
            self.waking.store(false, Ordering::Relaxed);
            return false;
        }
        true
    }

    pub fn resize(&self, token: u64, cols: u16, rows: u16) {
        let mut inner = self.inner.locked();
        if inner.client.as_ref().is_some_and(|c| c.token == token) {
            self.resize_locked(&mut inner, cols, rows);
        }
    }

    fn is_current(&self, token: u64) -> bool {
        self.inner.locked().client.as_ref().is_some_and(|c| c.token == token)
    }

    fn resize_locked(&self, inner: &mut Inner, cols: u16, rows: u16) {
        let (cols, rows) = (cols.max(2), rows.max(1));
        if (cols, rows) == (inner.screen.cols, inner.screen.rows) {
            return;
        }
        inner.screen.term.resize(TermSize::new(cols as usize, rows as usize));
        inner.screen.cols = cols;
        inner.screen.rows = rows;
        pty::set_size(self.pty().as_raw_fd(), cols, rows);
    }

    /// Hang up on its program (its whole process group), then kill it if it hasn't ended
    /// after a grace period.
    pub fn kill(self: &Arc<Self>) {
        self.killed.store(true, Ordering::Relaxed);
        // Asleep: there's no program to end, only the agent.
        {
            let mut inner = self.inner.locked();
            if matches!(inner.phase, Phase::Asleep(_)) && inner.exit.is_none() {
                inner.phase = Phase::Awake;
                inner.exit = Some(128 + libc::SIGHUP);
                self.ended_at.store(now_ms(), Ordering::Relaxed);
                drop(inner);
                (self.on_end)(self);
                return;
            }
        }
        let pgid = self.pid() as i32;
        unsafe { libc::kill(-pgid, libc::SIGHUP) };
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(KILL_GRACE);
            if !me.exited() {
                unsafe { libc::kill(-pgid, libc::SIGKILL) };
            }
        });
    }

    /// The session as `list` and `watch` report it.
    pub fn session(&self, now: u64) -> Session {
        let (exit, resting) = {
            let inner = self.inner.locked();
            (inner.exit, inner.phase != Phase::Awake)
        };
        let (title, bell) = {
            let m = self.meta.locked();
            (m.title.clone(), m.bell)
        };
        // A shell someone typed `claude` or `codex` into is that agent while it runs (the
        // shim skips shells nex-host already holds, so this is how those show up).
        let pid = self.pid();
        let job = (self.kind == proto::SHELL_KIND && exit.is_none()).then(|| pty::foreground(&self.pty(), pid)).flatten();
        let running = job.as_ref().and_then(|(_, argv)| detect_kind(argv)).map(str::to_string);
        let agent_pid = match &job {
            Some((pid, _)) if running.is_some() => *pid,
            _ => pid,
        };
        let kind = running.as_deref().unwrap_or(&self.kind);
        // Asleep, its program is gone: nothing of it to look up.
        let cli = clis::by_kind(kind).filter(|_| exit.is_none() && !resting);
        let home = cli.and_then(|c| self.cli_home.clone().or_else(|| c.home()));
        let claude = cli.zip(home.as_deref()).and_then(|(c, h)| c.session(h, agent_pid, clis::proc_start(agent_pid).as_deref()));
        let me = Running { pid: agent_pid, cwd: &self.cwd, session: claude.as_ref() };
        let subagents = cli.zip(home.as_deref()).map(|(c, h)| c.subagents(h, &me, nex_host::subagents::now_ms())).unwrap_or_default();
        let mut s = Session {
            id: self.id.clone(),
            kind: self.kind.clone(),
            name: claude.as_ref().and_then(|c| c.name.clone()).unwrap_or_else(|| self.name.clone()),
            cwd: self.cwd.clone(),
            argv: self.argv.clone(),
            pid,
            started: self.started,
            title,
            bell,
            attached: self.attached.load(Ordering::Relaxed),
            last_output: self.last_output.load(Ordering::Relaxed),
            last_input: self.last_input.load(Ordering::Relaxed),
            exit,
            claude,
            running,
            status: Status::Idle,
            parent: self.parent.clone(),
            role: self.role.clone(),
            last_message: self.last_message.load(Ordering::Relaxed),
            subagents,
        };
        s.status = if resting && exit.is_none() { Status::Sleeping } else { s.compute_status(now) };
        // Without a session file to say so (before it reaches its prompt, and in versions that
        // don't write one), a CLI asking the user something may show it only on its screen
        // (Claude Code: trusting the folder, a new MCP server, a tool's permission). Typing a
        // message in would answer it (Enter takes the default: "No, exit" when trusting the
        // folder).
        let marks = clis::by_kind(s.agent_kind()).map_or(&[][..], |c| c.dialog_marks());
        if !matches!(s.status, Status::Exited | Status::Sleeping)
            && !marks.is_empty()
            && s.claude.is_none()
            && shows_any(&self.text(DIALOG_LINES), marks)
        {
            s.status = Status::NeedsYou;
        }
        s
    }
}

/// The last `lines` lines of `term` (scrollback included) as plain text, wrapped lines joined
/// and trailing blank lines left off.
fn screen_text(term: &Term<Listener>, lines: usize) -> String {
    let grid = term.grid();
    let (history, screen, cols) = (grid.history_size() as i32, grid.screen_lines() as i32, grid.columns());
    let mut out: Vec<String> = Vec::new();
    let mut joining = false;
    for line in -history..screen {
        let row = &grid[Line(line)];
        let mut s = String::new();
        for c in 0..cols {
            let cell = &row[Column(c)];
            if !cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                s.push(cell.c);
            }
        }
        let wraps = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        let s = if wraps { s } else { s.trim_end().to_string() };
        match out.last_mut() {
            Some(last) if joining => last.push_str(&s),
            _ => out.push(s),
        }
        joining = wraps;
    }
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    let from = out.len().saturating_sub(lines);
    out[from..].join("\n")
}

/// `argv` (a resumed command line) with the conversation it names swapped for `--continue`
/// (the folder's latest), when it names one: what waking tries when resuming it fails.
fn continue_argv(argv: &[String]) -> Option<Vec<String>> {
    let at = argv.iter().position(|a| a == "--resume")?;
    let mut out = argv[..at].to_vec();
    out.push("--continue".into());
    out.extend(argv.iter().skip(at + 2).cloned());
    Some(out)
}

/// How many lines at the bottom of the screen a start-up dialog fits in.
const DIALOG_LINES: usize = 40;

/// Whether `screen` shows any of a CLI's [`dialog_marks`](nex_host::clis::AgentCli::dialog_marks).
fn shows_any(screen: &str, marks: &[&str]) -> bool {
    marks.iter().any(|m| screen.contains(m))
}

/// The agent CLI's kind (`claude`, `codex`), when `argv` runs one (directly or under node /
/// bun). See [`clis::detect`].
pub fn detect_kind(argv: &[String]) -> Option<&'static str> {
    clis::detect(argv).map(|c| c.kind())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_resync_leaves_line_drawing_and_insert_mode() {
        use alacritty_terminal::event::VoidListener;
        // Output cut off in DEC line drawing (G0 directly, or G1 shifted in), and in insert mode.
        for cut in ["\x1b(0", "\x1b)0\x0e", "\x1b[4h"] {
            let mut term = Term::new(term::Config::default(), &TermSize::new(20, 5), VoidListener);
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            parser.advance(&mut term, cut.as_bytes());
            parser.advance(&mut term, format!("{}{RESYNC_MODES}\x1b[Hqx\x1b[Hy", proto::RESET_MODES).as_bytes());
            let row = &term.grid()[Line(0)];
            assert_eq!((row[Column(0)].c, row[Column(1)].c), ('y', 'x'), "{cut:?}");
        }
    }

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn sees_claude_start_up_dialogs() {
        let dialog = |screen: &str| shows_any(screen, clis::CLAUDE.dialog_marks());
        let trust = " Quick safety check: Is this a project you created or one you trust?\n\n ❯ No, exit\n   Yes, I trust this folder\n\n Enter to confirm · Esc to cancel";
        assert!(dialog(trust));
        assert!(dialog(" New MCP server found in .mcp.json: db\n ❯ Use this server\n Enter to confirm · Esc to cancel"));
        assert!(dialog(" Bash command\n Do you want to proceed?\n ❯ 1. Yes\n   3. No\n\n Esc to cancel · Tab to amend"));
        assert!(!dialog("✻ Reading files… (esc to interrupt)"));
        assert!(!dialog("╭──────╮\n│ > Try \"fix the tests\" │\n╰──────╯\n  ? for shortcuts"));
        assert!(!shows_any(trust, clis::CODEX.dialog_marks()), "Codex has none");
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

    #[test]
    fn a_resume_that_fails_continues_instead() {
        assert_eq!(continue_argv(&v(&["claude", "--resume", "abc", "--model", "opus"])), Some(v(&["claude", "--continue", "--model", "opus"])));
        assert_eq!(continue_argv(&v(&["claude", "--continue"])), None, "nothing else to try");
    }
}
