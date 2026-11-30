//! The library's error type. The CLI (`cli.rs`) is the only place that turns it into text.

/// Everything that can go wrong in nex-context.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("sqlite: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    /// A tags query that doesn't compile against its grammar.
    #[error("tree-sitter query for {lang}: {msg}")]
    Query { lang: &'static str, msg: String },
    /// A file tree-sitter couldn't parse at all.
    #[error("parsing {path}: {msg}")]
    Parse { path: String, msg: String },
    /// Bad tool or CLI arguments.
    #[error("invalid arguments: {0}")]
    InvalidArgs(String),
    /// Files that changed, went, or appeared since they were indexed, so what the index says
    /// about them can't be trusted. The MCP dispatcher updates them and runs the call again.
    #[error("changed since indexed: {}", files.join(", "))]
    Stale { files: Vec<String> },
    #[error("not found: {0}")]
    NotFound(String),
    /// The index was written by a different schema version.
    #[error("index schema version {found}, expected {expected}: delete the index and run `nex-context index` again")]
    SchemaVersion { found: i64, expected: i64 },
    /// A declared stub a later change fills in.
    #[error("not implemented yet: {0}")]
    NotImplemented(&'static str),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
