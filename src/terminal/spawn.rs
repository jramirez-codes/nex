//! Starting a terminal: a local shell (also before the window exists), or a nex-host session on
//! a remote host, wrapped in the PTY thread and the emulator.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock, mpsc};
use std::time::Instant;

use alacritty_terminal::event::OnResize;
use alacritty_terminal::event_loop::{EventLoop, Notifier};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::Term;
use alacritty_terminal::tty;

use crate::config::Config;
use crate::platform;
#[cfg(unix)]
use crate::terminal::remote;
use crate::terminal::{EventProxy, GridSize, RemotePane, Terminal, osc7, term_config, window_size};

/// Where a terminal's output scanner reports what it found (see `osc7.rs`), and the window
/// context it repaints.
struct Scan {
    osc7: osc7::Slot,
    alert: osc7::Alert,
    agent_tag: osc7::AgentSlot,
    program: osc7::ProgramSlot,
    repaint: Arc<OnceLock<egui::Context>>,
}

impl Default for Scan {
    fn default() -> Self {
        let repaint = Arc::new(OnceLock::new());
        Scan {
            osc7: osc7::Slot::default(),
            alert: osc7::Alert::new(repaint.clone()),
            agent_tag: osc7::AgentSlot::default(),
            program: osc7::ProgramSlot::default(),
            repaint,
        }
    }
}

/// What [`Terminal::start`] wraps: the PTY and what's known about what runs in it.
struct SpawnSpec<P> {
    /// The PTY the terminal reads and writes.
    pty: P,
    /// Where the output scanner reports what it found.
    scan: Scan,
    /// The process id of the shell; 0 for a remote pane.
    pid: u32,
    /// The grid's size in cells.
    size: GridSize,
    /// A cell's size in pixels.
    cell_px: (u16, u16),
    /// The directory the shell started in, if known.
    cwd: Option<PathBuf>,
    /// The host and session, for a remote pane.
    remote: Option<RemotePane>,
}

impl Terminal {
    pub fn spawn(
        id: u64,
        cfg: &Config,
        command: Option<Vec<String>>,
        cwd: Option<PathBuf>,
        size: GridSize,
        cell_px: (u16, u16),
        ctx: &egui::Context,
    ) -> std::io::Result<Self> {
        let t = Self::spawn_detached(id, cfg, command, cwd, size, cell_px)?;
        t.attach(ctx);
        Ok(t)
    }

    /// Start the first shell before the window exists, so the shell's own startup (rc files,
    /// prompt) runs while the window, GPU context and fonts are set up. The size is a guess
    /// (the first frame resizes it to fit); [`Terminal::attach`] connects it to the window.
    pub fn spawn_early(cfg: &Config, command: Option<Vec<String>>, cwd: Option<PathBuf>) -> std::io::Result<Self> {
        // Roughly the default window with the default font: JetBrains Mono's advance is about
        // 0.6 em and egui's row height about 1.32 em. Only a starting point.
        let (w, h) = (cfg.font_size * 0.6, cfg.font_size * 1.32 * (1.0 + cfg.cell_height_adjust));
        let size = GridSize { cols: ((1060.0 / w) as usize).max(2), lines: ((600.0 / h) as usize).max(1) };
        Self::spawn_detached(1, cfg, command, cwd, size, (w as u16, h as u16))
    }

    /// Hand the terminal the window's egui context, so its output repaints the window.
    pub fn attach(&self, ctx: &egui::Context) {
        if self.repaint.set(ctx.clone()).is_ok() {
            // Output may already be waiting from before the window existed.
            ctx.request_repaint();
        }
    }

    fn spawn_detached(
        id: u64,
        cfg: &Config,
        command: Option<Vec<String>>,
        cwd: Option<PathBuf>,
        size: GridSize,
        cell_px: (u16, u16),
    ) -> std::io::Result<Self> {
        // `-e` (a program and its arguments), else `command` from the config, else the shell.
        let command = command.or_else(|| cfg.command.as_ref().map(|cmd| cmd.split_whitespace().map(str::to_string).collect()));
        let shell = command.filter(|p| !p.is_empty()).map(|mut parts| {
            let program = parts.remove(0);
            tty::Shell::new(program, parts)
        });
        let mut env = HashMap::from([
            ("TERM".to_string(), "xterm-256color".to_string()),
            ("COLORTERM".to_string(), "truecolor".to_string()),
            ("TERM_PROGRAM".to_string(), "nex".to_string()),
            ("TERM_PROGRAM_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string()),
            // What ssh passes on (as LC_*, which most servers accept), so a program on the
            // other end can tell it's in nex: nex-host's shim does (see nex-host/src/agent_setup/shim.rs).
            ("LC_TERMINAL".to_string(), "nex".to_string()),
            ("LC_TERMINAL_VERSION".to_string(), env!("CARGO_PKG_VERSION").to_string()),
        ]);
        env.extend(platform::shell_env());
        let options = platform::pty_options(shell, cwd.clone().filter(|p| p.is_dir()), env);

        let window_size = window_size(size, cell_px);
        let pty = tty::new(&options, window_size, id)?;
        let pid = platform::pty_pid(&pty);
        let scan = Scan::default();
        let pty = platform::scan_pty(pty, scan.osc7.clone(), scan.alert.clone(), scan.agent_tag.clone(), scan.program.clone())?;
        let mut t = Self::start(cfg, SpawnSpec { pty, scan, pid, size, cell_px, cwd, remote: None })?;
        t.refresh_process_info();
        Ok(t)
    }

    /// A pane whose shell is a `nex-host` session on `remote`'s host: the one in its
    /// `session` slot, or a new shell there (in `cwd` on the host, else home).
    #[cfg(unix)]
    pub fn spawn_remote(
        cfg: &Config,
        remote: RemotePane,
        cwd: Option<String>,
        size: GridSize,
        cell_px: (u16, u16),
        ctx: &egui::Context,
    ) -> std::io::Result<Self> {
        let scan = Scan::default();
        let start = remote::Start {
            host: remote.host.clone(),
            session: remote.session.clone(),
            keep: remote.keep,
            command: remote.command.clone(),
            cwd,
            cols: size.cols as u16,
            rows: size.lines as u16,
        };
        let pty = remote::open(start, scan.osc7.clone(), scan.alert.clone(), scan.agent_tag.clone())?;
        let link = pty.link.clone();
        let mut t = Self::start(cfg, SpawnSpec { pty, scan, pid: 0, size, cell_px, cwd: None, remote: Some(remote) })?;
        t.link = Some(link);
        t.process = "shell".into();
        t.rebuild_title();
        t.attach(ctx);
        Ok(t)
    }

    /// The terminal around `pty`, reading it on a thread of its own from now on.
    fn start<P>(cfg: &Config, spec: SpawnSpec<P>) -> std::io::Result<Self>
    where
        P: tty::EventedPty + OnResize + Send + 'static,
    {
        let SpawnSpec { pty, scan, pid, size, cell_px, cwd, remote } = spec;
        let Scan { osc7, alert, agent_tag, program, repaint } = scan;
        let (tx, events) = mpsc::channel();
        let visible = Arc::new(AtomicBool::new(true));
        let proxy = EventProxy { tx, ctx: repaint.clone(), visible: visible.clone() };
        let term = Arc::new(FairMutex::new(Term::new(term_config(cfg), &size, proxy.clone())));

        let event_loop = EventLoop::new(term.clone(), proxy, pty, true, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();

        let t = Self {
            term,
            notifier,
            #[cfg(test)]
            written: Default::default(),
            events,
            pid,
            size,
            cell_px,
            title: String::new(),
            #[cfg(test)]
            title_builds: 0,
            #[cfg(test)]
            proc_polls: 0,
            proc_stamp: 0,
            osc_title: None,
            osc_title_owner: String::new(),
            title_dir: None,
            process: String::new(),
            process_argv: Vec::new(),
            job: None,
            pending_command: None,
            pending_run: None,
            unsent: None,
            link: None,
            cwd,
            osc7,
            alert,
            agent_tag,
            program,
            exited: false,
            bell_at: None,
            attention: false,
            last_input: Instant::now(),
            awaiting_echo: false,
            scroll_accum: 0.0,
            generation: 0,
            last_output: Instant::now(),
            visible,
            repaint,
            snapshot: None,
            frame: None,
            remote,
        };
        Ok(t)
    }
}
