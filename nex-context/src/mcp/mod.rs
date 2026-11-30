//! The MCP server: newline-delimited JSON-RPC 2.0 over stdin/stdout, synchronous (serde_json
//! only, no async runtime). Each `tools/call` goes dispatch → tool → encoder → savings hook.
//!
//! ```text
//! mcp/
//!   mod.rs       serve: the read-dispatch-write loop
//!   protocol.rs  the JSON-RPC and MCP message shapes
//!   dispatch.rs  one request → its response
//! ```

pub mod dispatch;
pub mod protocol;

use std::io::{BufRead, Write};

use crate::ctx::Ctx;
use crate::{Error, Result};

/// The MCP protocol version this server speaks when the client asks for one it doesn't know.
pub const PROTOCOL_VERSION: &str = "2025-06-18";

/// Serve MCP on `input`/`output` until `input` ends.
///
/// STUB: fails with `NotImplemented` until the MCP change fills it in.
pub fn serve(_ctx: Ctx, _input: impl BufRead, _output: impl Write) -> Result<()> {
    Err(Error::NotImplemented("mcp::serve"))
}
