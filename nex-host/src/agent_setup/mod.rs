//! What nex-host sets up around the agent CLIs so they work with it: in the user's shell, in
//! the CLIs' own config, and on the command lines it starts them with.
//!
//! ```text
//! agent_setup/
//!   shim.rs      `nex-host shim`: `claude`, `codex`, `pi` and `opencode` typed in a nex pane
//!                start through nex-host; start here (skill.rs uses its marked blocks too)
//!   skill.rs     `nex-host skill`: the manual for agents, and installing it for each CLI
//!   symdex.rs    symdex (code intelligence) as agents' MCP server; `nex-host savings`
//! ```

pub mod shim;
pub mod skill;
pub mod symdex;
