//! Running a note's code block in a terminal (see [`Terminal::queue_run`]). One rule: the code
//! is sent only to a shell at a bracketed-paste prompt, in the right place, with nothing typed
//! there; otherwise it is dropped and [`Unsent`] says why.

mod folder;
mod holder;
#[cfg(all(test, target_os = "macos"))]
mod macos_tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alacritty_terminal::term::TermMode;

use crate::platform;
use crate::terminal::Terminal;

/// How long a terminal that could be at its prompt is waited for before giving up.
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

/// How long a host is waited for to give a shell at all: logging in may take typing.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(180);

/// The most one look adds to a wait: time with no frames (a hidden window) doesn't count.
const RUN_STEP: Duration = Duration::from_secs(1);

/// After this long, a waiting run is looked at only every [`SLOW_LOOK`].
const SLOW_AFTER: Duration = Duration::from_secs(5);
const SLOW_LOOK: Duration = Duration::from_millis(500);

/// How long bracketed paste has to have been on before it counts as a prompt. The terminal's
/// mode is read ahead of the titles still queued from before it, and bash turns the mode on
/// before it writes the prompt, which may name the folder.
const SETTLED: Duration = Duration::from_millis(200);

/// Window titles [`script`] sends, read by [`Terminal::run_marker`].
const MARK: &str = "nex-run:";
const STARTED: &str = "nex-run:started:";
const MISSING: &str = "nex-run:missing";
const UNKNOWN: &str = "nex-run:unknown-shell";

/// The folder [`script`] reports (OSC 7, host `localhost`) to take back whatever was reported
/// on the way there: it stands for no report. Sent in the stream, so what the shell reports
/// later is later.
const NO_REPORT: &str = "/nex-run";

/// Programs whose prompt takes sh commands.
const SHELLS: &[&str] = &["sh", "bash", "rbash", "zsh", "fish", "dash", "ash", "ksh", "mksh", "yash", "tcsh", "csh"];

/// The `sh` script that starts a login shell in `dir` of a host, and never one anywhere else:
/// a shell that falls back to the home folder would run the code there, and one that isn't in
/// [`SHELLS`] would read it as something else. `announce`: send [`STARTED`] and the home
/// folder first, so that what is typed before it (an ssh password) is told apart.
///
/// It holds no single quote and no doubled backslash, so that quoted once more it reads the
/// same to every login shell, fish and csh included.
pub fn script(dir: &str, announce: bool) -> String {
    let (set, word) = folder::word(dir);
    let shells = SHELLS.join("|");
    let started = match announce {
        true => format!("printf \"\\033]7;file://localhost{NO_REPORT}\\007\\033]0;{STARTED}%s\\007\" \"$HOME\"; "),
        false => String::new(),
    };
    let stop = |mark: &str, why: &str| format!("printf \"\\033]0;{mark}\\007\"; echo \"nex: {why}. Press Enter to close.\"; read -r _");
    let missing = stop(MISSING, "that folder can not be opened");
    let unknown = stop(UNKNOWN, "this login shell is not one Run knows");
    format!(
        "{set}if cd -- {word} 2>/dev/null; then s=\"${{SHELL:-/bin/sh}}\"; case \"${{s##*/}}\" in \
         {shells}) {started}exec \"$s\" -l;; *) {unknown};; esac; else {missing}; fi"
    )
}

/// Whether `argv` runs a [`script`].
#[cfg(unix)]
pub fn is_run_command(argv: &[String]) -> bool {
    argv.last().is_some_and(|script| script.contains(MARK))
}

/// Code waiting to be run.
pub(super) struct PendingRun {
    code: String,
    /// The note's folder, on the machine the code is for.
    folder: PathBuf,
    /// For a shell on a host, which only [`script`]'s folder will do for.
    on_host: bool,
    /// [`STARTED`] arrived.
    started: bool,
    /// The home folder it named.
    home: Option<String>,
    /// [`MISSING`] arrived.
    missing: bool,
    /// [`UNKNOWN`] arrived.
    unknown_shell: bool,
    /// `ssh` was seen in the foreground.
    saw_ssh: bool,
    /// A prompt could have shown at the last look: `waited` is of that, else of getting there.
    could_show: bool,
    waited: Duration,
    looked: Option<Instant>,
    /// Since when bracketed paste has been seen on (see [`SETTLED`]).
    bracketed_since: Option<Instant>,
    /// When something was last found reading the terminal beside the shell.
    held_at: Option<Instant>,
}

/// Why queued code wasn't run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsent {
    NoPrompt,
    NoLogin,
    Busy,
    Held,
    NotAShell,
    UnknownShell,
    WrongFolder,
    NoFolder,
    SshEnded,
    Disconnected,
    Typed,
    Closed,
}

impl Unsent {
    /// What the toast says.
    pub fn message(self) -> &'static str {
        match self {
            Unsent::NoPrompt => "Didn't run the code block: no prompt with bracketed paste showed up (shells such as dash don't have it).",
            Unsent::NoLogin => "Didn't run the code block: no shell on the host was reached in time.",
            Unsent::Busy => "Didn't run the code block: another program kept running in its terminal.",
            Unsent::Held => "Didn't run the code block: another program is reading its terminal.",
            Unsent::NotAShell => "Didn't run the code block: the program in its terminal isn't a shell Run knows.",
            Unsent::UnknownShell => "Didn't run the code block: the host's login shell isn't one Run knows.",
            Unsent::WrongFolder => "Didn't run the code block: its shell isn't in the project's folder.",
            Unsent::NoFolder => "Didn't run the code block: the project's folder couldn't be opened on its host.",
            Unsent::SshEnded => "Didn't run the code block: ssh ended before it could run.",
            Unsent::Disconnected => "Didn't run the code block: the connection to the host dropped.",
            Unsent::Typed => "Didn't run the code block: you typed in its terminal first.",
            Unsent::Closed => "Didn't run the code block: its terminal closed first.",
        }
    }
}

/// A remote pane's connection, as queued code sees it. A local pane is always `Up`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Link {
    Waiting,
    Up,
    /// It dropped: what the terminal last heard (bracketed paste) may no longer hold.
    Lost,
}

/// What a terminal is seen to be doing, for [`step`].
#[derive(Clone, Copy, Debug)]
struct Seen {
    /// Over an `ssh` of this pane's own, whose shell must first say it started.
    over_ssh: bool,
    on_host: bool,
    started: bool,
    missing: bool,
    unknown_shell: bool,
    exited: bool,
    link: Link,
    /// Bracketed paste is on: shells turn it on when their prompt takes input, and a
    /// password prompt never does.
    bracketed: bool,
    in_remote_session: bool,
    saw_ssh: bool,
    /// The foreground program is one of [`SHELLS`].
    shell: bool,
    /// Something the shell started reads the terminal beside it.
    held: bool,
    /// The shell is in the note's folder, as far as can be told.
    in_folder: bool,
    /// Something other than the shell holds the terminal.
    busy: bool,
    waited: Duration,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Wait,
    Send,
    Drop(Unsent),
}

/// Whether queued code can be sent now. Time running out only ever drops it.
fn step(s: Seen) -> Step {
    if s.missing {
        return Step::Drop(Unsent::NoFolder);
    }
    if s.unknown_shell {
        return Step::Drop(Unsent::UnknownShell);
    }
    if s.exited {
        return Step::Drop(Unsent::Closed);
    }
    if s.link == Link::Lost {
        return Step::Drop(Unsent::Disconnected);
    }
    // A shell that isn't in the `ssh` session is on this machine: it must never get the code.
    if s.on_host && !s.in_remote_session && (s.bracketed || s.saw_ssh) {
        return Step::Drop(Unsent::SshEnded);
    }
    if !s.on_host && s.bracketed && !s.busy && !s.shell {
        return Step::Drop(Unsent::NotAShell);
    }
    let place = if s.on_host { s.in_remote_session && (s.started || !s.over_ssh) } else { s.shell && !s.busy };
    if place && s.bracketed && s.link == Link::Up {
        return match (s.in_folder, s.held) {
            (false, _) => Step::Drop(Unsent::WrongFolder),
            (true, false) => Step::Send,
            // A prompt's helper ends by itself: waited for, as a job is.
            (true, true) if s.waited >= RUN_TIMEOUT => Step::Drop(Unsent::Held),
            (true, true) => Step::Wait,
        };
    }
    let (limit, why) = match could_show(s.link, s.over_ssh, s.started) {
        false => (LOGIN_TIMEOUT, Unsent::NoLogin),
        true if s.busy && !s.on_host => (RUN_TIMEOUT, Unsent::Busy),
        true => (RUN_TIMEOUT, Unsent::NoPrompt),
    };
    if s.waited >= limit { Step::Drop(why) } else { Step::Wait }
}

/// Whether a prompt could show: not while ssh or the host is still being logged in to.
fn could_show(link: Link, over_ssh: bool, started: bool) -> bool {
    link == Link::Up && (!over_ssh || started)
}

impl Terminal {
    /// Paste `code` into the shell and press Enter once it is at its prompt in `folder`, or
    /// give up on it (see [`Terminal::take_unsent`]).
    /// `on_host`: the pane runs a [`script`] on a host, over `ssh` or as a remote pane, and
    /// only that shell may get the code.
    pub fn queue_run(&mut self, code: String, on_host: bool, folder: &Path) {
        self.pending_run = Some(PendingRun {
            code,
            folder: folder.to_path_buf(),
            on_host,
            started: false,
            home: None,
            missing: false,
            unknown_shell: false,
            saw_ssh: false,
            could_show: false,
            waited: Duration::ZERO,
            looked: None,
            bracketed_since: None,
            held_at: None,
        });
    }

    /// How soon to look at what is queued again: `soon`, or less often for a long wait.
    pub fn pending_interval(&self, soon: Duration) -> Duration {
        match &self.pending_run {
            Some(run) if run.waited > SLOW_AFTER => SLOW_LOOK,
            _ => soon,
        }
    }

    /// Why code queued with `queue_run` was given up on, if it was since the last call.
    pub fn take_unsent(&mut self) -> Option<Unsent> {
        self.unsent.take()
    }

    fn drop_run(&mut self, why: Unsent) {
        self.pending_run = None;
        self.unsent = Some(why);
    }

    /// Whether `title` is one of [`script`]'s, noting what it says.
    pub(super) fn run_marker(&mut self, title: &str) -> bool {
        if let Some(run) = &mut self.pending_run {
            if let Some(home) = title.strip_prefix(STARTED) {
                // A title from on the way here names no folder of this shell's.
                self.title_dir = None;
                run.started = true;
                run.home = Some(home.to_string()).filter(|h| !h.is_empty());
            }
            run.missing |= title == MISSING;
            run.unknown_shell |= title == UNKNOWN;
        }
        title.starts_with(MARK)
    }

    /// The user typed or pasted: code sent after it would be joined to it, or go to what it
    /// started. Except before an `ssh` shell has started, where it answers ssh's questions.
    pub(super) fn typed(&mut self) {
        if let Some(run) = &self.pending_run
            && (self.remote.is_some() || !run.on_host || run.started)
        {
            self.drop_run(Unsent::Typed);
        }
    }

    /// Paste and run the queued code if the terminal is ready for it (see [`step`]).
    pub(super) fn flush_run(&mut self) {
        let Some(run) = &self.pending_run else { return };
        // A long wait doesn't read the process on every frame.
        if !self.exited && run.waited > SLOW_AFTER && run.looked.is_some_and(|at| at.elapsed() < SLOW_LOOK) {
            return;
        }
        // The folder as read now: the one kept from earlier reads stays when a read fails.
        let mut cwd = None;
        if !self.exited && self.remote.is_none() {
            let info = platform::proc_info(self.pid);
            cwd.clone_from(&info.cwd);
            self.apply_process_info(info);
        }
        let link = match self.link.as_ref().map(|changes| changes.load(Ordering::Relaxed)) {
            None | Some(1) => Link::Up,
            Some(0) => Link::Waiting,
            Some(_) => Link::Lost,
        };
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let in_remote_session = self.in_remote_session();
        let shell = SHELLS.contains(&self.process.trim_start_matches('-'));
        let (remote, busy, exited, pid) = (self.remote.is_some(), self.job.is_some(), self.exited, self.pid);
        // Both ways a shell says where it is, whatever host they name: once the host's shell
        // has started, everything the pane says is from there.
        let osc7 = self.osc7.lock().ok().and_then(|report| report.clone());
        let osc7 = osc7.filter(|r| r.host != "localhost" || r.path != NO_REPORT).map(|r| r.path);
        let reports = [osc7, self.title_dir.as_ref().map(|(_, dir)| dir.clone())];
        let Some(run) = &mut self.pending_run else { return };
        run.saw_ssh |= run.on_host && in_remote_session;
        let over_ssh = run.on_host && !remote;
        let now = Instant::now();
        let could = could_show(link, over_ssh, run.started);
        if could != run.could_show {
            (run.could_show, run.waited) = (could, Duration::ZERO);
        } else if let Some(looked) = run.looked {
            run.waited += now.duration_since(looked).min(RUN_STEP);
        }
        run.looked = Some(now);
        run.bracketed_since = if bracketed { run.bracketed_since.or(Some(now)) } else { None };
        let bracketed = run.bracketed_since.is_some_and(|since| now.duration_since(since) >= SETTLED);
        // Asked only of a shell that would otherwise be sent to.
        let local_prompt = !run.on_host && bracketed && !busy && shell && !exited;
        // Looking through the processes again only at the slower pace while one is there.
        let held = local_prompt
            && (run.held_at.is_some_and(|at| now.duration_since(at) < SLOW_LOOK) || {
                let held = holder::held(pid);
                run.held_at = held.then_some(now);
                held
            });
        let in_folder = if run.on_host {
            // A shell that reports nothing is taken to be where the script put it.
            let folder = run.folder.to_string_lossy();
            reports.iter().flatten().all(|at| folder::same(at, &folder, run.home.as_deref()))
        } else {
            local_prompt && cwd.is_some_and(|at| folder::same_here(&at, &run.folder))
        };
        let seen = Seen {
            over_ssh,
            on_host: run.on_host,
            started: run.started,
            missing: run.missing,
            unknown_shell: run.unknown_shell,
            exited,
            link,
            bracketed,
            in_remote_session,
            saw_ssh: run.saw_ssh,
            shell,
            held,
            in_folder,
            busy,
            waited: run.waited,
        };
        match step(seen) {
            Step::Wait => {}
            Step::Send => {
                if let Some(run) = self.pending_run.take() {
                    self.paste(&run.code);
                    self.write(b"\r".to_vec());
                }
            }
            Step::Drop(why) => self.drop_run(why),
        }
    }
}

#[cfg(test)]
mod tests;
