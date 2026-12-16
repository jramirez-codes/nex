//! An agent's sleeping and waking: what it would wake with, ending its program so it can
//! sleep, and starting it again.

use std::io;
use std::os::unix::process::ExitStatusExt;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use nex_host::clis;
use nex_host::proto::{self, Session, Status};

use super::{Agent, Inner, Out, Phase, Screen};
use crate::daemon::{log, redraw};
use crate::util::Locked;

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
pub(super) const WAKE_GRACE: Duration = Duration::from_secs(5);

/// What a woken agent's screen says until its program draws.
const WAKING: &[u8] = "\x1b[2J\x1b[H\r\n  waking\u{2026}\r\n".as_bytes();

/// What a sleeping agent wakes with: its conversation, and the command that resumes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rest {
    pub session_id: Option<String>,
    pub argv: Vec<String>,
}

impl Agent {
    /// Its program, asked to end so it can sleep, has: it's asleep.
    pub(super) fn fall_asleep(&self, inner: &mut Inner, how: &str) {
        let Phase::Dozing(rest) = &inner.phase else { return };
        inner.phase = Phase::Asleep(rest.clone());
        if let Some(c) = inner.client.take() {
            let _ = c.tx.send(Out::Close(format!("[{} is asleep]", self.kind)));
        }
        self.attached.store(false, Ordering::Relaxed);
        log(&format!("{} ({}) is asleep{how}", self.name, self.id));
    }

    /// Whether it's asleep, or on its way there: its program isn't taking anything in.
    pub fn resting(&self) -> bool {
        !matches!(self.inner.locked().phase, Phase::Awake)
    }

    /// Its exit code, and whether it's asleep or on its way there, as one look.
    pub(in crate::daemon) fn exit_and_resting(&self) -> (Option<i32>, bool) {
        let inner = self.inner.locked();
        (inner.exit, inner.phase != Phase::Awake)
    }

    /// What it would wake with if it slept now, for a CLI that can resume a conversation
    /// with every setting it was started with: the conversation its session file names, and
    /// its command line rewritten to resume it.
    pub fn rest(&self, now: u64) -> Option<Rest> {
        let cli = clis::by_kind(&self.kind)?;
        let session_id = self.session(now).claude.and_then(|c| c.session_id);
        // A conversation that isn't saved (Claude Code started with saving off) can't be
        // resumed: it would wake to nothing, and end.
        if let Some(id) = &session_id {
            let home = self.cli_home.clone().or_else(|| cli.home())?;
            if !cli.saved(&home, &self.cwd, id) {
                return None;
            }
        }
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
        nex_host::sys::kill_group(pgid, libc::SIGTERM);
        let me = self.clone();
        std::thread::spawn(move || {
            let dozing = |inner: &Inner| matches!(inner.phase, Phase::Dozing(_)) && inner.run == run && inner.child.is_some();
            std::thread::sleep(SLEEP_GRACE);
            if !dozing(&me.inner.locked()) {
                return;
            }
            nex_host::sys::kill_group(pgid, libc::SIGKILL);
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
            inner.before_wake = Some(redraw::screen_text(&inner.screen.term, BEFORE_WAKE_LINES));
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

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_resume_that_fails_continues_instead() {
        assert_eq!(continue_argv(&v(&["claude", "--resume", "abc", "--model", "opus"])), Some(v(&["claude", "--continue", "--model", "opus"])));
        assert_eq!(continue_argv(&v(&["claude", "--continue"])), None, "nothing else to try");
    }
}
