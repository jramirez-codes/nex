//! nex-context, the code-intelligence MCP server, when it's installed: agents nex-host
//! starts get it as an MCP server, and `nex-host savings` runs its dashboard. nex-host knows
//! it only by its command line (`nex-context serve`: MCP over stdio, in the current folder;
//! `nex-context savings [--json]`), never its code.
//!
//! Found on the `PATH` the agent will run with ([`path_of`]). Claude Code gets it through
//! `--mcp-config` and a file nex-host writes ([`paths::context_mcp_config`]), which adds to
//! the user's own servers rather than replacing them; Codex through `-c mcp_servers.…`
//! overrides, which merge into its `config.toml`. When it isn't on the `PATH`, nothing
//! changes.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

use nex_host::clis::{self, Cli};
use nex_host::paths;

/// The program's name, and the MCP server's name in the agents' configs.
pub const SERVER: &str = "nex-context";

/// What `nex-host savings` says when nex-context isn't on the `PATH`.
pub const MISSING: &str = "nex-context isn't installed (no `nex-context` on PATH); install it to see its token savings";

/// The `PATH` an agent started with `env` runs with: its `PATH` when `env` has one, else
/// this process's.
pub fn path_of(env: Option<&[(String, String)]>) -> OsString {
    let _ = env;
    unimplemented!("part 1")
}

/// The first executable file named [`SERVER`] in the folders of `path` (a `PATH` value),
/// as an absolute path. `None` when there is none.
pub fn find(path: &OsStr) -> Option<PathBuf> {
    let _ = path;
    unimplemented!("part 1")
}

/// Claude Code's MCP config naming nex-context at `bin`:
/// `{"mcpServers":{"nex-context":{"type":"stdio","command":"<bin>","args":["serve"]}}}`.
pub fn claude_config(bin: &Path) -> serde_json::Value {
    let _ = bin;
    unimplemented!("part 1")
}

/// Write [`claude_config`] for `bin` to `file` (creating its folder; replaced whole, through
/// a temporary file beside it and a rename).
pub fn write_claude_config(file: &Path, bin: &Path) -> io::Result<()> {
    let _ = (file, bin);
    unimplemented!("part 1")
}

/// What Claude Code's command line gets: `--mcp-config <file>`, and when `allow`,
/// `--allowedTools mcp__nex-context` so its tools don't stop at a permission prompt.
pub fn claude_args(file: &Path, allow: bool) -> Vec<String> {
    let _ = (file, allow);
    unimplemented!("part 1")
}

/// What Codex's command line gets: `-c mcp_servers.nex-context.command="<bin>"` and
/// `-c mcp_servers.nex-context.args=["serve"]` (each `-c` and its value two words; the
/// path a TOML string).
pub fn codex_args(bin: &Path) -> Vec<String> {
    let _ = bin;
    unimplemented!("part 1")
}

/// `argv` (a command line `cli` runs) with nex-context's arguments added, for nex-context at
/// `bin` and Claude Code's config `file`: Claude Code's at the end (before a `--`, if any:
/// its options take any number of values, so never right before a prompt), Codex's right
/// after the program (before any subcommand). Unchanged when it already has them (a
/// restored pane's command line), or `cli` is neither.
pub fn add_args(cli: Cli, argv: &mut Vec<String>, bin: &Path, file: &Path, allow: bool) {
    let _ = (cli, argv, bin, file, allow, clis::CLAUDE);
    unimplemented!("part 1")
}

/// For the daemon starting `argv` with `env`: when it runs Claude Code or Codex
/// ([`clis::detect`]) and nex-context is on its `PATH`, write Claude Code's config to
/// [`paths::context_mcp_config`] and [`add_args`]. Anything going wrong leaves `argv` as it
/// was, and is returned for the log.
pub fn wire(argv: &mut Vec<String>, env: Option<&[(String, String)]>, allow: bool) -> io::Result<()> {
    // Stub until part 1: changes nothing.
    let _ = (argv, env, allow, paths::context_mcp_config());
    Ok(())
}

/// `nex-host savings ARGS…`: run `nex-context savings ARGS…` from `path` (a `PATH` value),
/// its output straight to this terminal, and return its exit code. [`MISSING`] as an error
/// (kind `NotFound`) when it isn't there.
pub fn savings(args: &[String], path: &OsStr) -> io::Result<i32> {
    let _ = (args, path);
    unimplemented!("part 1")
}
