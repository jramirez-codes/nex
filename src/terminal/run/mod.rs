//! Running a note's code block in a terminal (see [`Terminal::queue_run`]). One rule: the code
//! is sent only to a shell at a bracketed-paste prompt, in the right place, with nothing typed
//! there; otherwise it is dropped and [`Unsent`] says why.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alacritty_terminal::term::TermMode;

use crate::terminal::Terminal;

/// How long a terminal that could be at its prompt is waited for before giving up.
const RUN_TIMEOUT: Duration = Duration::from_secs(60);

/// The most one look adds to that wait: time with no frames (a hidden window) doesn't count.
const RUN_STEP: Duration = Duration::from_millis(500);

/// Window titles [`script`] sends, read by [`Terminal::run_marker`].
const MARK: &str = "nex-run:";
const STARTED: &str = "nex-run:started";
const MISSING: &str = "nex-run:missing";

/// Programs whose prompt takes sh commands.
const SHELLS: &[&str] = &["sh", "bash", "rbash", "zsh", "fish", "dash", "ash", "ksh", "mksh", "yash", "tcsh", "csh"];

/// The `sh` script that starts a login shell in `dir` of a host, and never one anywhere else:
/// a shell that falls back to the home folder would run the code there. `announce`: send
/// [`STARTED`] first, so that what is typed before it (an ssh password) is told apart.
pub fn script(dir: &str, announce: bool) -> String {
    let word = crate::remote::cd_word(dir);
    let started = if announce { format!("printf \"\\033]0;{STARTED}\\007\"; ") } else { String::new() };
    format!(
        "if cd -- {word} 2>/dev/null; then {started}exec \"${{SHELL:-/bin/sh}}\" -l; fi; \
         printf \"\\033]0;{MISSING}\\007\"; echo \"nex: that folder can not be opened. Press Enter to close.\"; read -r _"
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
    /// For a shell on a host, which only [`script`]'s folder will do for.
    on_host: bool,
    /// [`STARTED`] arrived.
    started: bool,
    /// [`MISSING`] arrived.
    missing: bool,
    /// `ssh` was seen in the foreground.
    saw_ssh: bool,
    /// How long it has waited while a prompt could have shown, and the last look that counted.
    waited: Duration,
    looked: Option<Instant>,
}

/// Why queued code wasn't run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsent {
    NoPrompt,
    NotAShell,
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
            Unsent::NotAShell => "Didn't run the code block: its terminal isn't at a shell on this machine.",
            Unsent::NoFolder => "Didn't run the code block: the note's folder couldn't be opened on its host.",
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
    exited: bool,
    link: Link,
    /// Bracketed paste is on: shells turn it on when their prompt takes input, and a
    /// password prompt never does.
    bracketed: bool,
    in_remote_session: bool,
    saw_ssh: bool,
    /// The foreground program is one of [`SHELLS`].
    shell: bool,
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
        return Step::Send;
    }
    if s.waited >= RUN_TIMEOUT { Step::Drop(Unsent::NoPrompt) } else { Step::Wait }
}

impl Terminal {
    /// Paste `code` into the shell and press Enter once it is at its prompt, or give up on it
    /// (see [`Terminal::take_unsent`]).
    /// `on_host`: the pane runs a [`script`] on a host, over `ssh` or as a remote pane, and
    /// only that shell may get the code.
    pub fn queue_run(&mut self, code: String, on_host: bool) {
        self.pending_run = Some(PendingRun { code, on_host, started: false, missing: false, saw_ssh: false, waited: Duration::ZERO, looked: None });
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
            run.started |= title == STARTED;
            run.missing |= title == MISSING;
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
        if self.pending_run.is_none() {
            return;
        }
        if !self.exited {
            self.refresh_process_info();
        }
        let link = match self.link.as_ref().map(|changes| changes.load(Ordering::Relaxed)) {
            None | Some(1) => Link::Up,
            Some(0) => Link::Waiting,
            Some(_) => Link::Lost,
        };
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let in_remote_session = self.in_remote_session();
        let shell = SHELLS.contains(&self.process.trim_start_matches('-'));
        let (remote, busy, drawn, exited) = (self.remote.is_some(), self.job.is_some(), self.generation > 0, self.exited);
        let Some(run) = &mut self.pending_run else { return };
        run.saw_ssh |= run.on_host && in_remote_session;
        let over_ssh = run.on_host && !remote;
        // Count the wait only while a prompt could show: not while ssh or the host is still
        // being logged in to, or a program runs.
        let could_show = link == Link::Up && if run.on_host { run.started || !over_ssh } else { drawn && !busy };
        let now = Instant::now();
        if could_show && let Some(looked) = run.looked {
            run.waited += now.duration_since(looked).min(RUN_STEP);
        }
        run.looked = could_show.then_some(now);
        let seen = Seen {
            over_ssh,
            on_host: run.on_host,
            started: run.started,
            missing: run.missing,
            exited,
            link,
            bracketed,
            in_remote_session,
            saw_ssh: run.saw_ssh,
            shell,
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
