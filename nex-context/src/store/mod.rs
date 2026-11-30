//! Where the index lives: trait [`Store`] and its SQLite implementation.
//!
//! ```text
//! store/
//!   mod.rs     trait Store, StoreCounts, where the index goes by default
//!   sqlite.rs  SqliteStore: rusqlite (bundled), WAL, a schema version
//! ```

pub mod sqlite;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use sqlite::SqliteStore;

use crate::Result;
use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node, NodeKey, NodeKind, RawRef};

/// The directory under a repository's root the index goes in by default.
pub const DEFAULT_DIR: &str = ".nex-context";

/// The index file for the repository at `root`: `<root>/.nex-context/index.db`. The directory
/// gets a `.gitignore` of `*` when the store creates it, so it never shows up in `git status`.
pub fn default_db_path(root: &Path) -> PathBuf {
    root.join(DEFAULT_DIR).join("index.db")
}

/// How much is in a store.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoreCounts {
    pub files: usize,
    pub nodes: usize,
    pub edges: usize,
}

/// The index of one repository. Reads take `&self`; only indexing writes.
pub trait Store: Send {
    /// The repository's root: file paths in the index are relative to it.
    fn root(&self) -> &Path;

    /// Every indexed file's record, by path.
    fn file_records(&self) -> Result<HashMap<String, FileRecord>>;

    /// In one transaction: replace everything stored for each of `upserts`' files with what
    /// they hold (file record, nodes, raw references), drop `removals` (paths) entirely, and
    /// mark the edges stale ([`Store::edges_stale`]). Edges are left alone: call
    /// [`Store::replace_edges`] after.
    fn apply(&mut self, upserts: &[FileIndex], removals: &[String]) -> Result<()>;

    /// Replace every edge in the index with `edges`, and mark them current.
    fn replace_edges(&mut self, edges: &[Edge]) -> Result<()>;

    /// Whether files changed since the edges were last resolved (an [`Store::apply`] without
    /// the [`Store::replace_edges`] after it, say because the process was killed in between).
    fn edges_stale(&self) -> Result<bool>;

    /// The resolver's view of every node.
    fn node_keys(&self) -> Result<Vec<NodeKey>>;

    /// Every raw reference in the index.
    fn raw_refs(&self) -> Result<Vec<RawRef>>;

    fn counts(&self) -> Result<StoreCounts>;

    /// Indexed files whose path starts with `prefix` (all when `None`), sorted by path,
    /// skipping `offset` and returning at most `limit`.
    fn files(&self, prefix: Option<&str>, offset: usize, limit: usize) -> Result<Vec<FileRecord>>;

    fn file(&self, path: &str) -> Result<Option<FileRecord>>;

    /// Nodes in `path`, in source order.
    fn nodes_in_file(&self, path: &str) -> Result<Vec<Node>>;

    fn node(&self, id: &str) -> Result<Option<Node>>;

    /// Nodes whose name or qualified name is exactly `name`, only in `file` if given, at most
    /// `limit`, sorted by id.
    fn nodes_named(&self, name: &str, file: Option<&str>, limit: usize) -> Result<Vec<Node>>;

    /// Nodes whose name contains `pattern` (case-insensitive), of `kind` if given, sorted by
    /// name then id, skipping `offset`, at most `limit`.
    fn search_nodes(&self, pattern: &str, kind: Option<NodeKind>, offset: usize, limit: usize) -> Result<Vec<Node>>;

    /// Edges into node `id` (of `kind` if given), highest confidence first, at most `limit`.
    fn edges_to(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>>;

    /// Edges out of node `id` (of `kind` if given), highest confidence first, at most `limit`.
    fn edges_from(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>>;
}
