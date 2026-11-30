//! Where the index lives: trait [`Store`] and its implementation, [`SnapshotStore`]: one
//! snapshot file, written whole and atomically, loaded into in-memory indexes.
//!
//! ```text
//! store/
//!   mod.rs       trait Store, StoreCounts, where the index goes by default
//!   format.rs    the snapshot file: header, checksum, postcard payload; atomic write; write lock
//!   mem.rs       MemIndex: a snapshot with its lookup indexes; the pure apply/replace_edges
//!   snapshot.rs  SnapshotStore: the Store over a snapshot file (or memory); sync reloads a changed one
//!   tests.rs     the store on disk: crashes, bad files, concurrent writers and readers
//! ```

pub mod format;
pub mod mem;
pub mod snapshot;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub use snapshot::SnapshotStore;

use crate::Result;
use crate::lang::Languages;
use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node};

/// The directory under a repository's root the index goes in by default.
pub const DEFAULT_DIR: &str = ".nex-context";

/// The index file for the repository at `root`: `<root>/.nex-context/index.snap`. The directory
/// gets a `.gitignore` of `*` when the store creates it, so it never shows up in `git status`.
pub fn default_index_path(root: &Path) -> PathBuf {
    root.join(DEFAULT_DIR).join("index.snap")
}

/// How much is in a store.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StoreCounts {
    pub files: usize,
    pub nodes: usize,
    pub edges: usize,
}

/// One node as [`Store::scan_nodes`] shows it: the node, and its name and qualified name in
/// lowercase (for case-insensitive matching without lowercasing every node on every search).
#[derive(Debug, Clone, Copy)]
pub struct NodeEntry<'a> {
    pub node: &'a Node,
    pub name_lower: &'a str,
    pub qual_lower: &'a str,
}

/// The index of one repository. Reads take `&self`; only indexing writes.
///
/// Reads answer from the index as it was at the last [`Store::sync`] (or write): a long-lived
/// store (`serve`) calls `sync` once per tool call to pick up what other processes wrote.
pub trait Store: Send {
    /// The repository's root: file paths in the index are relative to it.
    fn root(&self) -> &Path;

    /// Load the index again if another process replaced it since this store last loaded or
    /// wrote it. Cheap when nothing changed (one look at the file's header).
    fn sync(&self) -> Result<()>;

    /// Every indexed file's record, by path.
    fn file_records(&self) -> Result<HashMap<String, FileRecord>>;

    /// Atomically (all of it or none, for every reader): replace everything stored for each of `upserts`' files with what
    /// they hold (file record, nodes, raw references), drop `removals` (paths) entirely, and
    /// mark the edges stale ([`Store::edges_stale`]). Edges are left alone: call
    /// [`Store::replace_edges`] after.
    fn apply(&mut self, upserts: &[FileIndex], removals: &[String]) -> Result<()>;

    /// [`Store::apply`] and then resolve the edges again, in one write: only the references the
    /// change can affect, or all of them when the edges were stale before (see
    /// `index::resolve::resolve_changed`). Leaves the edges current.
    fn apply_and_resolve(&mut self, upserts: &[FileIndex], removals: &[String], langs: &Languages) -> Result<()>;

    /// Replace every edge in the index with `edges`, and mark them current.
    fn replace_edges(&mut self, edges: &[Edge]) -> Result<()>;

    /// Whether files changed since the edges were last resolved (an [`Store::apply`] without
    /// the [`Store::replace_edges`] after it, say because the process was killed in between), or
    /// by another version of the resolver.
    fn edges_stale(&self) -> Result<bool>;

    /// Whether the repository's Go modules (its go.mod files) changed since the edges were
    /// resolved, so they must be resolved again though no indexed file changed.
    fn go_modules_changed(&self) -> Result<bool>;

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

    /// Call `visit` with every node, in no particular order, without copying any.
    fn scan_nodes(&self, visit: &mut dyn FnMut(NodeEntry<'_>)) -> Result<()>;

    /// Edges into node `id` (of `kind` if given), highest confidence first, at most `limit`.
    fn edges_to(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>>;

    /// Edges out of node `id` (of `kind` if given), highest confidence first, at most `limit`.
    fn edges_from(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Result<Vec<Edge>>;
}
