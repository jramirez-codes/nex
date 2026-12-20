//! One terminal "surface": a PTY + child process, the alacritty VT state machine, and the
//! bookkeeping (title, cwd, foreground process) shown in pane headers and tabs: the label is
//! stored and rebuilt only when one of those changes, not asked for anew each frame. A remote
//! pane's "PTY" is a `nex-host` session on a host nex connects to itself (see `remote.rs`).
//! Starting one is in `spawn.rs`; what it runs (process, ssh host, agent) in `process.rs`.

pub mod input;
pub mod osc7;
mod process;
pub use process::process_info_differs;
#[cfg(unix)]
pub mod remote;
pub mod search;
pub mod snapshot;
mod spawn;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, Notify, OnResize, WindowSize};
use alacritty_terminal::event_loop::{Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Term};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle as AnsiCursorStyle, Rgb};

use crate::config::{Config, CursorStyle};
use crate::render::{self, FrameKey};
use crate::terminal::snapshot::Snapshot;

/// Forwards terminal events from the PTY thread to the UI thread and wakes egui up.
#[derive(Clone)]
pub struct EventProxy {
    tx: Sender<Event>,
    /// Set once the window exists (the first shell is started before it; see
    /// [`Terminal::spawn_early`]). Until then events just queue up for the first frame.
    ctx: Arc<OnceLock<egui::Context>>,
    /// Whether the pane is on screen. New output in a hidden pane (a background tab) doesn't
    /// repaint the window; it's picked up whenever the next frame runs anyway.
    visible: Arc<AtomicBool>,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let visible = self.visible.load(Ordering::Relaxed);
        // Bells, replies the program waits on and exit are handled promptly even when hidden;
        // plain output isn't repainted for at all, and a title only shows in the tab strip, so
        // a quarter second late is fine (Claude Code retitles several times a second, which
        // N background agents would turn into a window that never stops repainting).
        let repaint = match &event {
            Event::Wakeup => visible.then_some(Duration::ZERO),
            Event::Title(_) | Event::ResetTitle | Event::MouseCursorDirty | Event::CursorBlinkingChange => {
                Some(if visible { Duration::ZERO } else { HIDDEN_TITLE_REPAINT })
            }
            _ => Some(Duration::ZERO),
        };
        let _ = self.tx.send(event);
        if let Some(delay) = repaint
            && let Some(ctx) = self.ctx.get()
        {
            if delay.is_zero() {
                ctx.request_repaint();
            } else {
                ctx.request_repaint_after(delay);
            }
        }
    }
}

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

/// How soon a hidden pane's new title is drawn: it shows in the tab strip, but a quarter
/// second late is fine.
const HIDDEN_TITLE_REPAINT: Duration = Duration::from_millis(250);

/// How long a frame that sent keys to a shell waits for their echo, so it is drawn in that
/// same frame instead of the next one (see [`Terminal::await_echo`]).
pub const ECHO_WAIT: Duration = Duration::from_millis(3);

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

    /// Act on one event from the PTY thread.
    fn handle_event(&mut self, ctx: &egui::Context, cfg: &Config, event: Event) {
        if matches!(event, Event::Wakeup) {
            self.generation += 1;
            self.last_output = Instant::now();
        }
        match event {
            Event::Title(title) => {
                self.refresh_process_info_for_title();
                self.osc_title_owner.clone_from(&self.process);
                if self.in_remote_session()
                    && let Some(dir) = osc7::title_dir(&title)
                {
                    self.title_dir = Some((self.foreground_pid(), dir.to_string()));
                }
                self.osc_title = Some(title);
                self.rebuild_title();
            }
            Event::ResetTitle => {
                self.osc_title = None;
                self.rebuild_title();
            }
            Event::ClipboardStore(_, text) => ctx.copy_text(text),
            Event::ClipboardLoad(..) => {} // Reading the clipboard via OSC 52 is not allowed.
            Event::ColorRequest(index, format) => {
                let color = {
                    let term = self.term.lock();
                    term.colors()[index]
                };
                let rgb = color.unwrap_or_else(|| {
                    let c = render::default_indexed_color(index, cfg);
                    Rgb { r: c.r(), g: c.g(), b: c.b() }
                });
                self.write(format(rgb).into_bytes());
            }
            Event::PtyWrite(text) => self.write(text.into_bytes()),
            Event::TextAreaSizeRequest(format) => {
                let text = format(window_size(self.size, self.cell_px));
                self.write(text.into_bytes());
            }
            Event::Bell => {
                self.bell_at = Some(Instant::now());
                self.attention = true;
            }
            Event::ChildExit(_) | Event::Exit => self.exited = true,
            Event::MouseCursorDirty | Event::CursorBlinkingChange | Event::Wakeup => {}
        }
    }

    /// Drain events produced by the PTY thread since the last frame.
    pub fn process_events(&mut self, ctx: &egui::Context, cfg: &Config) {
        while let Ok(event) = self.events.try_recv() {
            self.handle_event(ctx, cfg, event);
        }
        if self.alert.take() {
            self.attention = true;
        }
        self.flush_pending_command();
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

    /// If input was sent since the last call, wait up to `timeout` for the program's output
    /// (its echo) and handle it as [`Terminal::process_events`] does, so the frame that sent
    /// a key also draws what it typed. Returns whether output arrived. Returns at once when
    /// nothing was typed.
    pub fn await_echo(&mut self, ctx: &egui::Context, cfg: &Config, timeout: Duration) -> bool {
        if !std::mem::take(&mut self.awaiting_echo) {
            return false;
        }
        // The PTY thread sends `Wakeup` after it has parsed new output into the grid, so once
        // one is here the echo is drawable.
        let deadline = Instant::now() + timeout;
        let mut woke = false;
        while !woke {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else { break };
            let Ok(event) = self.events.recv_timeout(left) else { break };
            woke = matches!(event, Event::Wakeup);
            self.handle_event(ctx, cfg, event);
        }
        self.process_events(ctx, cfg);
        woke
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

    /// Build the label again, after a change to something it is made of.
    fn rebuild_title(&mut self) {
        #[cfg(test)]
        {
            self.title_builds += 1;
        }
        self.title = compose_title(self.osc_title.as_deref(), &self.osc_title_owner, &self.process, self.cwd.as_deref());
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

    pub fn has_pending_command(&self) -> bool {
        self.pending_command.is_some()
    }

    /// Send the queued command if the shell is ready, or has had long enough.
    fn flush_pending_command(&mut self) {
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

    /// The label shown in pane headers, e.g. "Node ~/Sites/rex-snake": the title the
    /// foreground program set, else its name and directory. Kept up to date as those change,
    /// so this only hands out the stored text.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Label the terminal `title` until something it is built from changes (for tests).
    #[cfg(test)]
    pub fn set_title(&mut self, title: &str) {
        title.clone_into(&mut self.title);
    }
}

/// A terminal's label (see [`Terminal::title`]): the program's own title while the process
/// that set it (`osc_title_owner`) is still the foreground one, else `Process ~/dir`.
fn compose_title(osc_title: Option<&str>, osc_title_owner: &str, process: &str, cwd: Option<&std::path::Path>) -> String {
    if let Some(t) = osc_title.filter(|t| !t.trim().is_empty())
        && osc_title_owner == process
    {
        return t.to_string();
    }
    let mut name = process.to_string();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    match cwd {
        Some(cwd) => format!("{name} {}", crate::uri::tilde(cwd)),
        None => name,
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
mod tests {
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

    use super::compose_title;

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

        use super::{Event, EventListener, EventProxy};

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
}
