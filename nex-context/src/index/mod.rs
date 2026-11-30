//! Indexing a repository: walk it (respecting `.gitignore`), extract each changed file's
//! symbols and references in parallel, store them, then resolve the references into edges.
//! Incremental: a file whose blake3 hash matches the stored one is skipped.
//!
//! ```text
//! index/
//!   mod.rs      index_repo: the whole run, and its IndexStats
//!   walk.rs     which files to index (the `ignore` crate) and their languages
//!   extract.rs  one file → FileIndex, with a tree-sitter tags query
//!   resolve.rs  raw references → edges, by name and scope, with a confidence
//! ```

pub mod extract;
pub mod resolve;
pub mod walk;

use std::path::Path;
use std::time::Duration;

use crate::Result;
use crate::lang::Languages;
use crate::store::Store;

/// What an [`index_repo`] run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexStats {
    /// Source files found by the walk.
    pub scanned: usize,
    /// Of those, the new or changed files that were parsed again.
    pub reindexed: usize,
    /// Files in the index that are gone from disk (or no longer indexable).
    pub removed: usize,
    /// Nodes and edges in the index afterwards.
    pub nodes: usize,
    pub edges: usize,
    pub elapsed: Duration,
}

/// Bring `store`'s index of the repository at `root` up to date.
///
/// STUB: fails with `NotImplemented` until the indexing change fills it in.
pub fn index_repo(_root: &Path, _store: &mut dyn Store, _langs: &Languages) -> Result<IndexStats> {
    Err(crate::Error::NotImplemented("index_repo"))
}
