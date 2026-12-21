//! `nex-host`: the helper nex installs on an ssh host (in `~/.nex/bin`) so coding agents
//! started from nex keep running after the pane they were started in closes.
//!
//! ```text
//! nex-host/src/
//!   lib.rs        this file: the library, what nex links
//!   proto/        what nex and nex-host say to each other (shared with nex)
//!   clis/         the agent CLIs (Claude Code, Codex), each a module behind one interface:
//!                 telling their command lines, their session files, sub-agents, transcripts
//!   subagents.rs  sub-agents an agent runs inside its own process: what the CLIs share
//!   transcript.rs a sub-agent's transcript as terminal text, followed live (its tab)
//!   paths.rs      where nex-host keeps its socket and lock (~/.nex/run)
//!   notes.rs      project notes: a folder's markdown notes in .nex/notes (shared with nex)
//!   sys.rs        the raw system calls used in more than one place, each a safe function:
//!                 terminal size and modes, file lock, signals, process groups
//!   util.rs       small helpers for both sides: a lock a panicked thread left poisoned, the
//!                 clock, shell quoting, durations, a file's first line, the home folder
//!   testing.rs    what the tests share (lib, daemon and end-to-end): waiting, temp folders, messages
//!
//!   main.rs       the `nex-host` program: its subcommands (the modules below are its own)
//!   daemon/       the background process that owns the agents:
//!     agent/        one agent: its process, and the screen it has drawn (mod.rs), sleeping and
//!                   waking (sleep.rs), its pane (pane.rs), messages typed in (typer.rs)
//!     pty.rs        the pty and process it runs in: login shell, environment, size
//!     redraw.rs     that screen as escape sequences, for a pane attaching to it
//!     broker.rs     the daemon's post office: addresses, mailboxes, `recv` waiting on one
//!     mail.rs, lifecycle.rs, serve.rs, retire.rs  messages, agents coming and going,
//!                   one connection, handing over to a newer nex-host
//!   attach.rs     `nex-host attach`: a pane's view of one agent
//!   client.rs     talking to the daemon (starting it when it isn't running)
//!   commands/     the commands agents use to work with each other (`spawn`, `send`, `done`, …)
//!   pipeline/     pipelines: stages of agents, run with those same commands
//!   shim.rs       `nex-host shim`: `claude` and `codex` typed in a nex pane start through nex-host
//!   skill.rs      the manual for agents, and installing it for Claude Code, Codex and Pi
//!   context.rs    symdex (code intelligence) as agents' MCP server; `nex-host savings`
//! ```
//!
//! Without the default `daemon` feature only `proto`, `clis`, `subagents`, `transcript`,
//! `notes`, `paths`, `sys` and `util` are built: that's what nex itself uses.

#![warn(clippy::undocumented_unsafe_blocks)]

pub mod clis;
pub mod notes;
pub mod paths;
pub mod proto;
pub mod subagents;
#[cfg(unix)]
pub mod sys;
#[doc(hidden)]
pub mod testing;
pub mod transcript;
pub mod util;
