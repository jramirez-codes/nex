//! One terminal "surface": a PTY + child process, the alacritty VT state machine, and the
//! bookkeeping (title, cwd, foreground process) shown in pane headers and tabs: the label is
//! stored and rebuilt only when one of those changes, not asked for anew each frame. A remote
//! pane's "PTY" is a `nex-host` session on a host nex connects to itself (see `remote.rs`).
//!
//! The folder, starting with the [`Terminal`] struct here:
//! - `spawn`: starting one; `process`: what it runs (process, ssh host, agent).
//! - `events`: what the PTY thread sends and what is done about it.
//! - `title`: the pane's label.
//! - `input`: keys and mouse to bytes; `osc7`: the working directory a shell reports.
//! - `snapshot`: a copy of the screen to draw; `search`: finding text in it.
//! - `remote`: a pane on a `nex-host` session; `tests`: tests of the terminal as a whole.

mod events;
pub mod input;
pub mod osc7;
mod process;
pub use events::{ECHO_WAIT, EventProxy};
pub use process::process_info_differs;
#[cfg(unix)]
pub mod remote;
pub mod search;
pub mod snapshot;
mod spawn;
mod title;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle as AnsiCursorStyle};

use crate::config::{Config, CursorStyle};
use crate::render::FrameKey;
use crate::terminal::snapshot::Snapshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridSize {
    pub cols: usize,
    pub lines: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// How long a restored command waits for its shell to be ready before it's typed anyway.
const PENDING_COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

/// How long queued code waits for a shell without bracketed paste before it's sent to it.
const RUN_UNBRACKETED_AFTER: Duration = Duration::from_secs(2);

/// How long queued code waits for a prompt before it's given up on.
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

/// Code waiting to be run (see [`Terminal::queue_run`]).
struct PendingRun {
    code: String,
    over_ssh: bool,
    queued: Instant,
}

/// What to do about queued code now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunStep {
    Wait,
    Send,
    Drop,
}

/// What a shell is seen to be doing, for [`run_step`].
#[derive(Clone, Copy, Debug)]
struct RunState {
    over_ssh: bool,
    /// Bracketed paste is on: shells turn it on when their prompt takes input, and a
    /// password prompt never does.
    bracketed: bool,
    in_remote_session: bool,
    /// Something other than the shell holds the terminal.
    busy: bool,
    drawn: bool,
    waited: Duration,
}

/// Whether queued code can be sent yet. Time running out only ever drops it: someone may be
/// typing a password.
fn run_step(s: RunState) -> RunStep {
    // A shell that isn't in the `ssh` session is on this machine: it must never get the code.
    if s.over_ssh && s.bracketed && !s.in_remote_session {
        return RunStep::Drop;
    }
    if s.waited >= RUN_TIMEOUT {
        return RunStep::Drop;
    }
    let ready = if s.over_ssh { s.bracketed } else { !s.busy && s.drawn && (s.bracketed || s.waited >= RUN_UNBRACKETED_AFTER) };
    if ready { RunStep::Send } else { RunStep::Wait }
}

pub struct Terminal {
    pub term: Arc<FairMutex<Term<EventProxy>>>,
    notifier: Notifier,
    /// Every byte written to the shell, for tests to read back.
    #[cfg(test)]
    pub written: std::sync::Mutex<Vec<u8>>,
    events: Receiver<Event>,
    pid: u32,
    size: GridSize,
    cell_px: (u16, u16),

    /// The label shown in pane headers and tabs (see [`Terminal::title`]), built from the
    /// four fields below it and from `cwd`. Whatever writes one of those calls
    /// [`Terminal::rebuild_title`], so reading the label costs nothing.
    title: String,
    /// How many times the label was built, and how many times the OS was asked what the
    /// shell is running: both are meant to happen on a change, not on every frame or title.
    #[cfg(test)]
    pub title_builds: usize,
    #[cfg(test)]
    pub proc_polls: usize,
    /// How many process reads were applied (see [`Terminal::process_stamp`]).
    proc_stamp: u64,
    /// Title set by the program via OSC 0/2.
    pub osc_title: Option<String>,
    /// Foreground process at the time the title was set; the title only applies while that
    /// process is still in the foreground (so a shell's prompt title doesn't label `node`).
    osc_title_owner: String,
    /// The directory the last `user@host: dir` title named while an `ssh` session (or a
    /// remote pane's shell) was in the foreground, with that process's pid. Kept while a
    /// program on the host shows a title of its own (Claude Code, vim, tmux), which would
    /// otherwise leave nex not knowing where the remote shell is.
    title_dir: Option<(u32, String)>,
    /// Name of the foreground process (e.g. `fish`, `node`, `nvim`).
    pub process: String,
    /// The foreground process's command line (to reconnect to an `ssh` session's host).
    process_argv: Vec<String>,
    /// The foreground job's pid while the shell is running something (see `ProcInfo::job`).
    job: Option<u32>,
    /// A restored command waiting to be typed into the shell once it is ready, and when it
    /// was queued (see [`Terminal::queue_command`]).
    pending_command: Option<(String, Instant)>,
    /// Code waiting to be pasted into the shell and run.
    pending_run: Option<PendingRun>,
    /// Queued code was given up on (see [`Terminal::take_unsent`]).
    unsent: bool,
    /// The foreground process's working directory, as of the last process poll.
    pub cwd: Option<PathBuf>,
    /// The directory the shell last reported with OSC 7 (see [`osc7`]).
    osc7: osc7::Slot,
    /// Raised when the program sends a notification OSC (see [`osc7::Alert`]).
    alert: osc7::Alert,
    /// The `nex-host` agent this pane's ssh session is showing, if it said (see [`osc7`]).
    agent_tag: osc7::AgentSlot,
    pub exited: bool,
    pub bell_at: Option<Instant>,
    /// The program rang the bell or sent a notification since the user last looked at this
    /// pane (shown as a dot on its tab).
    pub attention: bool,
    /// Last time the user typed into this pane (keeps the cursor solid while typing).
    pub last_input: Instant,
    /// Input was sent since the last [`Terminal::await_echo`]: its echo hasn't been waited for.
    awaiting_echo: bool,
    /// Fractional scroll accumulated from smooth (pixel) wheel deltas.
    pub scroll_accum: f32,
    /// Bumped whenever the PTY produced output (used to refresh search results).
    pub generation: u64,
    /// When the PTY last produced output (the Agents pane's "working" fallback).
    pub last_output: Instant,
    visible: Arc<AtomicBool>,
    /// The window's egui context, shared with the [`EventProxy`].
    repaint: Arc<OnceLock<egui::Context>>,
    /// The last copy of the screen taken for painting; its buffers are reused.
    snapshot: Option<Snapshot>,
    /// The shapes last drawn for this pane and what they were built from.
    frame: Option<(FrameKey, Vec<egui::Shape>)>,
    /// Where the shell runs when it isn't on this machine (see `remote.rs`).
    pub remote: Option<RemotePane>,
}

/// A pane whose shell is a `nex-host` session on a host nex is connected to itself.
// Remote panes open on unix only (see `App::spawn_remote_pane`).
#[cfg_attr(not(unix), allow(dead_code))]
#[derive(Clone)]
pub struct RemotePane {
    pub host: Arc<crate::remote::ssh::host::RemoteHost>,
    /// The session's id, once the host has started it.
    pub session: Arc<std::sync::Mutex<Option<String>>>,
    /// Closing the pane only detaches from the session (an agent), instead of ending it.
    pub keep: bool,
    /// What a new session runs instead of a shell (a sub-agent's tab: `nex-host subagent`).
    pub command: Option<Vec<String>>,
}

impl Terminal {
    /// Apply a reloaded config to this running terminal (scrollback and cursor). Colors may
    /// have changed too, so the next frame is drawn from scratch.
    pub fn apply_config(&mut self, cfg: &Config) {
        self.term.lock().set_options(term_config(cfg));
        self.frame = None;
    }

    pub fn size(&self) -> GridSize {
        self.size
    }

    /// Mark the pane as on or off screen (see [`EventProxy`]).
    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::Relaxed);
    }

    /// The shapes to draw this pane: the last frame's if `key` is unchanged, otherwise
    /// `build` run on a fresh copy of the screen (the lock is held only for the copy).
    pub fn frame_shapes(&mut self, key: FrameKey, build: impl FnOnce(&Snapshot) -> Vec<egui::Shape>) -> &[egui::Shape] {
        if self.frame.as_ref().is_none_or(|(k, _)| *k != key) {
            let previous = self.snapshot.take();
            let snap = self.snapshot.insert(Snapshot::capture(&self.term.lock(), previous));
            self.frame = Some((key, build(snap)));
        }
        self.frame.as_ref().map_or(&[], |(_, shapes)| shapes)
    }

    /// A copy of the last frame's shapes (to draw a pane hidden by zoom while it fades out).
    pub fn shapes(&self) -> Vec<egui::Shape> {
        self.frame.as_ref().map(|(_, shapes)| shapes.clone()).unwrap_or_default()
    }

    /// Take the last frame's shapes (to keep drawing a closed pane while it fades out).
    pub fn take_shapes(&mut self) -> Vec<egui::Shape> {
        self.frame.take().map(|(_, shapes)| shapes).unwrap_or_default()
    }

    /// Send raw bytes to the child process.
    pub fn write(&self, bytes: impl Into<std::borrow::Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        #[cfg(test)]
        self.written.lock().unwrap().extend_from_slice(&bytes);
        self.notifier.notify(bytes);
    }

    /// Send user input: snaps the viewport back to the bottom and clears the selection.
    pub fn input(&mut self, bytes: Vec<u8>) {
        {
            let mut term = self.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.last_input = Instant::now();
        self.awaiting_echo = true;
        self.write(bytes);
    }

    /// The scrollback offset of the screen last drawn for this pane (see
    /// [`Terminal::frame_shapes`]), read without locking the terminal; `None` before the
    /// first frame.
    pub fn drawn_display_offset(&self) -> Option<usize> {
        self.snapshot.as_ref().map(|s| s.display_offset)
    }

    pub fn paste(&mut self, text: &str) {
        let bracketed = self.term.lock().mode().contains(term::TermMode::BRACKETED_PASTE);
        let text = text.replace("\r\n", "\n").replace('\n', "\r");
        let bytes = if bracketed {
            // Strip any embedded end-of-paste markers so pasted text can't escape the bracket.
            let text = text.replace("\x1b[201~", "");
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.into_bytes()
        };
        self.input(bytes);
    }

    pub fn resize(&mut self, size: GridSize, cell_px: (u16, u16)) {
        if size == self.size && cell_px == self.cell_px {
            return;
        }
        self.size = size;
        self.cell_px = cell_px;
        self.notifier.on_resize(window_size(size, cell_px));
        self.term.lock().resize(size);
    }

    pub fn scroll(&mut self, lines: i32) {
        self.term.lock().scroll_display(Scroll::Delta(lines));
    }

    pub fn scroll_to(&mut self, scroll: Scroll) {
        self.term.lock().scroll_display(scroll);
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string().filter(|s| !s.is_empty())
    }

    /// Type `argv` into the shell once it is ready: it has drawn something (its prompt) and
    /// nothing else holds the terminal (rc files can run programs that read input). Typed
    /// rather than run in its place, so it lands in history and quitting it leaves the shell.
    pub fn queue_command(&mut self, argv: &[String]) {
        if argv.is_empty() {
            return;
        }
        let line = argv.iter().map(|a| nex_host::util::shell_quote(a, false)).collect::<Vec<_>>().join(" ");
        self.pending_command = Some((line, Instant::now()));
    }

    /// Paste `code` into the shell and press Enter once it is at its prompt, or give up on it
    /// if it never gets to one (see [`Terminal::take_unsent`]).
    /// `over_ssh`: the pane runs `ssh`, and only a shell on that host may get it.
    pub fn queue_run(&mut self, code: String, over_ssh: bool) {
        self.pending_run = Some(PendingRun { code, over_ssh, queued: Instant::now() });
    }

    /// Whether code queued with `queue_run` was given up on since the last call.
    pub fn take_unsent(&mut self) -> bool {
        std::mem::take(&mut self.unsent)
    }

    /// Whether a queued command or code is still to be sent.
    pub fn has_pending_command(&self) -> bool {
        self.pending_command.is_some() || self.pending_run.is_some()
    }

    /// Send what is queued, if the shell is ready for it.
    fn flush_pending_command(&mut self) {
        self.flush_command();
        self.flush_run();
    }

    /// Send the queued command if the shell is ready, or has had long enough.
    fn flush_command(&mut self) {
        let Some((_, queued)) = &self.pending_command else { return };
        let overdue = queued.elapsed() >= PENDING_COMMAND_TIMEOUT;
        if !overdue {
            if self.generation == 0 {
                return;
            }
            self.refresh_process_info();
            if self.job.is_some() {
                return;
            }
        }
        if let Some((line, _)) = self.pending_command.take()
            && !self.exited
        {
            self.write(format!("{line}\r").into_bytes());
        }
    }

    /// Paste and run the queued code if the shell is at its prompt (see [`run_step`]).
    fn flush_run(&mut self) {
        let Some(run) = &self.pending_run else { return };
        let (over_ssh, waited) = (run.over_ssh, run.queued.elapsed());
        if self.exited {
            self.pending_run = None;
            return;
        }
        self.refresh_process_info();
        let state = RunState {
            over_ssh,
            bracketed: self.term.lock().mode().contains(term::TermMode::BRACKETED_PASTE),
            in_remote_session: self.in_remote_session(),
            busy: self.job.is_some(),
            drawn: self.generation > 0,
            waited,
        };
        match run_step(state) {
            RunStep::Wait => {}
            RunStep::Send => {
                if let Some(run) = self.pending_run.take() {
                    self.paste(&run.code);
                    self.write(b"\r".to_vec());
                }
            }
            RunStep::Drop => {
                self.pending_run = None;
                self.unsent = true;
            }
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // Stops the PTY thread; dropping the PTY sends SIGHUP to the child.
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

fn window_size(size: GridSize, cell_px: (u16, u16)) -> WindowSize {
    WindowSize { num_lines: size.lines as u16, num_cols: size.cols as u16, cell_width: cell_px.0, cell_height: cell_px.1 }
}

/// The emulator settings that come from the user's config.
fn term_config(cfg: &Config) -> term::Config {
    let shape = match cfg.cursor_style {
        CursorStyle::Block => CursorShape::Block,
        CursorStyle::Bar => CursorShape::Beam,
        CursorStyle::Underline => CursorShape::Underline,
    };
    term::Config {
        scrolling_history: cfg.scrollback_limit,
        default_cursor_style: AnsiCursorStyle { shape, blinking: cfg.cursor_blink },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
