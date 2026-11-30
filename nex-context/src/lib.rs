//! `nex-context`: a code-intelligence MCP server. It indexes a repository into symbols and
//! the references between them, and serves agents exactly the code they ask for (a symbol's
//! source, a file's signatures, an outline) instead of whole files, to save them tokens.
//!
//! ```text
//! nex-context/src/
//!   model/    the data: Node (a symbol), Edge (a reference between two), FileRecord
//!   lang/     trait Language: a tree-sitter grammar plus a tags query (lang/queries/*.scm),
//!             one file per language; the registry of them
//!   index/    walk the repo (respecting .gitignore) → extract in parallel → resolve references;
//!             incremental by blake3 content hash
//!   store/    trait Store and SnapshotStore, where the index lives
//!   query/    pure functions over a Store: outline, summary, symbol_source, callers, …
//!   tools/    trait Tool, one file per MCP tool, and their registry
//!   wire/     ToolResult (typed tables + text blocks) and the encoders that render it
//!   mcp/      the stdio JSON-RPC MCP server: dispatch → tool → encoder → savings hook
//!   savings/  Tokenizer and Ledger: what each response costs and saves
//!   cli.rs    index | serve | outline | symbol | savings
//!   ctx.rs    Ctx: everything a tool call needs, passed explicitly (no global state)
//!   error.rs  the library's Error
//! ```

pub mod cli;
pub mod ctx;
pub mod error;
pub mod index;
pub mod lang;
pub mod mcp;
pub mod model;
pub mod query;
pub mod savings;
pub mod store;
pub mod tools;
pub mod wire;

pub use ctx::{Ctx, Session};
pub use error::{Error, Result};
