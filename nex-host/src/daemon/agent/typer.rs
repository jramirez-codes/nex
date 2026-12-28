//! An agent's words going in and coming out: messages typed into it, and its screen read
//! back as text.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Weak};
use std::time::Duration;

use alacritty_terminal::term;
use nex_host::proto;

use super::{Agent, Phase};
use crate::daemon::{log, redraw};
use crate::util::{Locked, now_ms};

/// How long after a message's paste its Enter is sent.
#[cfg(not(test))]
const BEFORE_ENTER: Duration = Duration::from_millis(200);
/// Long enough for a test's program to react to the paste, however busy the machine is.
#[cfg(test)]
const BEFORE_ENTER: Duration = Duration::from_millis(1500);
/// How long after that Enter the next message waits.
const AFTER_ENTER: Duration = Duration::from_millis(300);
/// How often a program that began asking something is looked at again.
const BLOCKED_POLL: Duration = Duration::from_millis(100);

/// A message to type in.
pub(super) struct Typed {
    text: String,
    /// Whoever sent it wants it typed in even if its program is asking something.
    forced: bool,
}

/// Types messages in, on a thread of its own.
struct Typer {
    agent: Weak<Agent>,
    typed: Receiver<Typed>,
    /// Messages received while an earlier one waits.
    later: VecDeque<Typed>,
    typing: Arc<AtomicUsize>,
}

impl Typer {
    fn run(mut self) {
        while let Some(m) = self.later.pop_front().or_else(|| self.typed.recv().ok()) {
            if self.type_one(m).is_none() {
                break;
            }
        }
        let left = self.later.len() + self.typed.try_iter().count();
        if left > 0 {
            log(&format!("{left} more message(s) stay in its mailbox, not typed in"));
        }
    }

    /// Type `m` in: a paste, then Enter. `None` when the agent has gone or exited.
    fn type_one(&mut self, m: Typed) -> Option<()> {
        let agent = self.ready(m.forced)?;
        let _ = (&*agent.pty()).write_all(&proto::paste(&m.text, agent.takes_paste()));
        drop(agent);
        std::thread::sleep(BEFORE_ENTER);
        let agent = self.ready(m.forced)?;
        let _ = (&*agent.pty()).write_all(b"\r");
        drop(agent);
        std::thread::sleep(AFTER_ENTER);
        self.typing.fetch_sub(1, Ordering::Relaxed);
        Some(())
    }

    /// The agent, once its program isn't asking the user something, as it says itself: the
    /// Enter of a message would answer. A `forced` message doesn't wait, nor for one that
    /// does. `None` when the agent has gone or exited.
    fn ready(&mut self, forced: bool) -> Option<Arc<Agent>> {
        loop {
            let a = self.agent.upgrade()?;
            if a.exited() {
                log(&format!("{} ({}) has exited: a message for it stays in its mailbox, not typed in", a.name, a.id));
                return None;
            }
            if forced || !a.asking() {
                return Some(a);
            }
            drop(a);
            self.later.extend(self.typed.try_iter());
            match self.later.iter().position(|m| m.forced).and_then(|i| self.later.remove(i)) {
                Some(m) => self.type_one(m)?,
                None => std::thread::sleep(BLOCKED_POLL),
            }
        }
    }
}

impl Agent {
    /// Typing messages in: each one a paste, then Enter a moment later (straight after it,
    /// TUIs such as Codex take the Enter as part of the paste), then a pause so the next
    /// one is a turn of its own. Starts the thread that does it for what `typed` receives.
    pub(super) fn start_typer(self: &Arc<Self>, typed: Receiver<Typed>) -> io::Result<()> {
        let typer = Typer { agent: Arc::downgrade(self), typed, later: VecDeque::new(), typing: self.typing.clone() };
        std::thread::Builder::new().name(format!("typer-{}", self.id)).spawn(move || typer.run())?;
        Ok(())
    }

    /// Type `text` in as a message, whoever is attached (it's queued behind any before it).
    /// It doesn't count as the user typing. While its program says it is asking the user
    /// something the message waits, unless the sender `forced` it. While it's asleep (or
    /// going to sleep) nothing can be typed in: `text` is handed back.
    pub fn type_in(&self, text: String, forced: bool) -> Result<(), String> {
        {
            let inner = self.inner.locked();
            if inner.phase != Phase::Awake {
                return Err(text);
            }
            // Counted under the lock `doze` checks it under: it never sleeps on a message.
            self.typing.fetch_add(1, Ordering::Relaxed);
        }
        if let Err(e) = self.typer.send(Typed { text, forced }) {
            self.typing.fetch_sub(1, Ordering::Relaxed);
            return Err(e.0.text);
        }
        self.last_message.store(now_ms(), Ordering::Relaxed);
        // A message answered quickly mustn't leave it counted idle from before.
        self.idle_since.store(0, Ordering::Relaxed);
        Ok(())
    }

    /// Whether its program has asked for pastes to be marked (bracketed), which one with an
    /// input of its own does once that is up.
    pub fn takes_paste(&self) -> bool {
        self.inner.locked().screen.term.mode().contains(term::TermMode::BRACKETED_PASTE)
    }

    /// Its last `lines` lines (scrollback included) as plain text, wrapped lines joined and
    /// trailing blank lines left off.
    pub fn text(&self, lines: usize) -> String {
        redraw::screen_text(&self.inner.locked().screen.term, lines)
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
            _ => redraw::screen_text(&inner.screen.term, lines),
        }
    }
}
