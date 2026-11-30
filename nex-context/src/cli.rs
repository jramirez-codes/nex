//! The `nex-context` command line:
//!
//! ```text
//! nex-context index [ROOT]                         index (or update the index of) a repository
//! nex-context serve [--root ROOT]                  update the index, then serve MCP on stdio
//! nex-context outline [ROOT] [--prefix P] [--format F]   print the repository outline
//! nex-context symbol NAME [--root ROOT] [--file F] [--format F]   print a symbol's source
//! nex-context savings [--json]                     the token-savings dashboard (not yet)
//! nex-context --version | --help
//! ```
//!
//! Every command also takes `--db PATH` (default `ROOT/.nex-context/index.db`). This is the only
//! place errors become text and exit codes.

use std::process::ExitCode;

/// Run the command line `args` (without the program name).
///
/// STUB: prints usage until the CLI change fills it in.
pub fn run(_args: Vec<String>) -> ExitCode {
    eprintln!("nex-context: not implemented yet");
    ExitCode::FAILURE
}
