//! `nex-host`: the helper nex installs on an ssh host (in `~/.nex/bin`) so coding agents
//! started from nex keep running after the pane they were started in closes.
//!
//! New here? `proto/mod.rs` says what the two sides tell each other, and `daemon/mod.rs` how the
//! agents are kept. Each folder's `mod.rs` maps its files.
//!
//! ```text
//! nex-host/src/
//!   lib.rs        this file: the library, what nex links
//!   proto/        what nex and nex-host say to each other (shared with nex)
//!   clis/         the agent CLIs (Claude Code, Codex, Pi, OpenCode), each a module behind one interface:
//!                 telling their command lines, their session files, sub-agents, transcripts
//!   subagents/    sub-agents an agent runs inside its own process: what the CLIs share, and
//!                 a sub-agent's transcript as terminal text, followed live (its tab)
//!   notes/        project notes: a folder's markdown notes in .nex/notes (shared with nex)
//!   plumbing/     paths, system calls, small helpers, what the tests share
//!
//!   main.rs       the `nex-host` program: runs its subcommands (the folders below are its own)
//!   daemon/       the background process that owns the agents: their ptys and screens, their
//!                 mail, sleeping and waking, one thread per connection
//!   client/       talking to the daemon (starting it when it isn't running), and
//!                 `nex-host attach`: a pane's view of one agent
//!   commands/     the command line, and the commands agents use to work with each other
//!                 (`spawn`, `send`, `done`, …)
//!   pipeline/     pipelines: stages of agents, run with those same commands
//!   agent_setup/  what's set up around the CLIs: the shell shim, the manual, symdex
//! ```
//!
//! Without the default `daemon` feature only the library is built: that's what nex itself uses.

#![warn(clippy::undocumented_unsafe_blocks)]

pub mod clis;
pub mod notes;
mod plumbing;
pub mod program_status;
pub mod proto;
pub mod subagents;

#[doc(hidden)]
pub use plumbing::testing;
pub use plumbing::{awake, paths, util};
#[cfg(unix)]
pub use plumbing::{sys, tree};
pub use subagents::transcript;
