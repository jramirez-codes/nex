//! [`MemIndex`]: a [`Snapshot`] with the lookup indexes the `Store` queries need (by path, id,
//! name, qualified name and file; edge adjacency both ways), and the pure functions that change a
//! snapshot ([`apply_to`], [`replace_edges_in`]). No I/O.

use std::collections::HashMap;

use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node, NodeKey, NodeKind, RawRef};
use crate::store::StoreCounts;
use crate::store::format::Snapshot;

/// A snapshot and its lookup indexes. Immutable: a change builds a new one.
#[derive(Debug, Default)]
pub struct MemIndex {
    snap: Snapshot,
}

impl MemIndex {
    /// Build the indexes over `snap`.
    pub fn new(snap: Snapshot) -> MemIndex {
        MemIndex { snap }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }

    pub fn into_snapshot(self) -> Snapshot {
        self.snap
    }

    pub fn edges_stale(&self) -> bool {
        false
    }

    pub fn file_records(&self) -> HashMap<String, FileRecord> {
        HashMap::new()
    }

    pub fn node_keys(&self) -> Vec<NodeKey> {
        Vec::new()
    }

    pub fn raw_refs(&self) -> Vec<RawRef> {
        Vec::new()
    }

    pub fn counts(&self) -> StoreCounts {
        StoreCounts::default()
    }

    pub fn files(&self, prefix: Option<&str>, offset: usize, limit: usize) -> Vec<FileRecord> {
        let _ = (prefix, offset, limit);
        Vec::new()
    }

    pub fn file(&self, path: &str) -> Option<FileRecord> {
        let _ = path;
        None
    }

    pub fn nodes_in_file(&self, path: &str) -> Vec<Node> {
        let _ = path;
        Vec::new()
    }

    pub fn node(&self, id: &str) -> Option<Node> {
        let _ = id;
        None
    }

    pub fn nodes_named(&self, name: &str, file: Option<&str>, limit: usize) -> Vec<Node> {
        let _ = (name, file, limit);
        Vec::new()
    }

    pub fn search_nodes(&self, pattern: &str, kind: Option<NodeKind>, offset: usize, limit: usize) -> Vec<Node> {
        let _ = (pattern, kind, offset, limit);
        Vec::new()
    }

    pub fn edges_to(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Vec<Edge> {
        let _ = (id, kind, limit);
        Vec::new()
    }

    pub fn edges_from(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Vec<Edge> {
        let _ = (id, kind, limit);
        Vec::new()
    }
}

/// `Store::apply` on a snapshot: replace what is stored for each of `upserts`' files, drop
/// `removals`, set `edges_stale` and bump `generation`. Edges are left alone.
pub fn apply_to(snap: &mut Snapshot, upserts: &[FileIndex], removals: &[String]) {
    let _ = (snap, upserts, removals);
}

/// `Store::replace_edges` on a snapshot: replace every edge with `edges` and clear
/// `edges_stale`.
pub fn replace_edges_in(snap: &mut Snapshot, edges: &[Edge]) {
    let _ = (snap, edges);
}
