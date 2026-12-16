//! An agent's words going in and coming out: messages typed into it, and its screen read
//! back as text.

use std::sync::atomic::Ordering;

use super::{Agent, Phase};
use crate::daemon::redraw;
use crate::util::{Locked, now_ms};

impl Agent {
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
