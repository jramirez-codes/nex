//! An agent's words going in and coming out: messages typed into it, and its screen read
//! back as text.

use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use alacritty_terminal::term;
use nex_host::proto;

use super::{Agent, Phase};
use crate::daemon::redraw;
use crate::util::{Locked, now_ms};

/// How long after a message's paste its Enter is sent.
const BEFORE_ENTER: Duration = Duration::from_millis(200);
/// How long after that Enter the next message waits.
const AFTER_ENTER: Duration = Duration::from_millis(300);

impl Agent {
    /// Typing messages in: each one a paste, then Enter a moment later (straight after it,
    /// TUIs such as Codex take the Enter as part of the paste), then a pause so the next
    /// one is a turn of its own. Starts the thread that does it for what `typed` receives.
    pub(super) fn start_typer(self: &Arc<Self>, typed: Receiver<String>) -> io::Result<()> {
        let weak = Arc::downgrade(self);
        let typing = self.typing.clone();
        std::thread::Builder::new().name(format!("typer-{}", self.id)).spawn(move || {
            for text in typed {
                let Some(agent) = weak.upgrade() else { break };
                if agent.exited() {
                    break;
                }
                let bracketed = agent.inner.locked().screen.term.mode().contains(term::TermMode::BRACKETED_PASTE);
                let _ = (&*agent.pty()).write_all(&proto::paste(&text, bracketed));
                drop(agent);
                std::thread::sleep(BEFORE_ENTER);
                let Some(agent) = weak.upgrade() else { break };
                let _ = (&*agent.pty()).write_all(b"\r");
                drop(agent);
                std::thread::sleep(AFTER_ENTER);
                typing.fetch_sub(1, Ordering::Relaxed);
            }
        })?;
        Ok(())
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
