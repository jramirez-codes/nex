//! A sub-agent's transcript as terminal text, followed live: what a sub-agent's tab in nex
//! shows. A sub-agent (see [`crate::subagents`]) runs inside its agent's process and has no
//! terminal, only the file it writes as it goes, so its tab prints that file and keeps
//! printing what's added: the task it was given, what it says, each tool call on one line
//! and the start of each result. It's read-only, and says so.
//!
//! Each CLI knows its own file ([`AgentCli::render`](crate::clis::AgentCli::render), in its
//! module under [`crate::clis`]): which lines are the task, what it says, its tool calls and
//! their results, and how to tell it has finished. [`Printer`] is how it prints them, the
//! same for every CLI.
//!
//! [`Renderer`] turns one line of the file into what to print (skipping anything it doesn't
//! know or can't parse); [`follow()`] reads the file as it grows. `nex-host subagent` runs it
//! for an agent on an ssh host, a hidden `nex --follow-subagent` for one in a local pane.
//!
//! ```text
//! printer.rs  how a line of the file looks on the terminal, the same for every CLI
//! follow.rs   reading the file as it grows, and holding the tab open
//! ```
//!
//! Start here with [`run`], then `follow.rs`.

mod follow;
mod printer;

#[cfg(unix)]
pub use follow::quiet_stdin;
pub use follow::{Follower, follow, hold};
pub use printer::{ARG_CHARS, Printer, cut, key_arg, text_of};

use std::io::{self, Write};
use std::path::Path;

use crate::clis::Cli;

use printer::{BOLD, DIM, GREEN, RESET, clean};

/// The tab's one dim line saying what it is.
pub const READ_ONLY: &str = "Sub-agent transcript \u{00b7} read-only: it follows the agent's file, typing here does nothing";

/// Turns the file's lines into what the tab prints, for the CLI that wrote it.
pub struct Renderer {
    cli: Cli,
    out: Printer,
}

impl Renderer {
    pub fn new(cli: Cli) -> Renderer {
        Renderer { cli, out: Printer::default() }
    }

    /// Whose file it is.
    pub fn cli(&self) -> Cli {
        self.cli
    }

    /// The file itself said the sub-agent has finished.
    pub fn finished(&self) -> bool {
        self.out.finished
    }

    /// What to print for `line` (one JSON line of the file), one string per terminal line.
    /// Malformed or unknown lines print nothing.
    pub fn line(&mut self, line: &str) -> Vec<String> {
        let line = line.trim();
        if line.is_empty() {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Vec::new() };
        self.cli.render(&v, &mut self.out);
        std::mem::take(&mut self.out.lines)
    }
}

/// The line printed once it has finished.
pub fn finished_line() -> String {
    format!("{GREEN}{BOLD}\u{2714} Finished{RESET}{DIM} \u{00b7} the transcript stays here; close the tab when you're done{RESET}")
}

/// Print a one-line explanation for a sub-agent whose transcript can't be found.
pub fn missing(out: &mut impl Write, why: &str) -> io::Result<()> {
    // It names the ids it was given.
    write!(out, "\x1b[?25l{DIM}{READ_ONLY}{RESET}\n\n{}\n", clean(why))?;
    out.flush()
}

/// The whole tab: the transcript at `path` followed to its end, then held on screen.
/// `None`: it couldn't be found; `why` says so instead.
pub fn run(path: Option<&Path>, why: &str) -> io::Result<i32> {
    #[cfg(unix)]
    quiet_stdin();
    let mut out = io::stdout().lock();
    match path {
        Some(p) => follow(p, None, &mut out, || false)?,
        None => missing(&mut out, why)?,
    }
    drop(out);
    hold();
    Ok(0)
}

/// What the CLIs' transcript tests share.
#[cfg(test)]
pub(crate) mod testing {
    /// `lines` without their escape sequences (the styling).
    pub(crate) fn strip(lines: &[String]) -> Vec<String> {
        lines
            .iter()
            .map(|l| {
                let mut out = String::new();
                let mut chars = l.chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '\x1b' {
                        for d in chars.by_ref() {
                            if d.is_ascii_alphabetic() {
                                break;
                            }
                        }
                    } else {
                        out.push(c);
                    }
                }
                out
            })
            .collect()
    }
}
