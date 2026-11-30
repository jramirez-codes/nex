//! Shared by the per-language fixture tests: index a fixture repository under
//! `tests/fixtures/<name>/` in memory (walk → extract → resolve, no store), then look at what
//! came out.

#![allow(dead_code)]

use std::path::{Path, PathBuf};

use nex_context::index::{extract, resolve, walk};
use nex_context::lang::Languages;
use nex_context::model::{Edge, EdgeKind, Node, NodeKey, RawRef};

/// What indexing a fixture yields.
pub struct Indexed {
    pub nodes: Vec<Node>,
    pub refs: Vec<RawRef>,
    pub edges: Vec<Edge>,
    /// The files indexed, repository-relative.
    pub files: Vec<String>,
}

pub fn fixture_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("fixtures").join(name)
}

/// Index the fixture repository `tests/fixtures/<name>`. Panics if any file fails to extract.
pub fn index_fixture(name: &str) -> Indexed {
    index_dir(&fixture_dir(name))
}

/// Index the repository at `root`.
pub fn index_dir(root: &Path) -> Indexed {
    let langs = Languages::all();
    let mut nodes = Vec::new();
    let mut refs = Vec::new();
    let mut files = Vec::new();
    for file in walk::walk(root, &langs).unwrap() {
        let lang = langs.get(file.lang).unwrap();
        let src = std::fs::read(&file.abs).unwrap();
        let index = extract::extract(&file.rel, &src, lang).unwrap_or_else(|e| panic!("{}: {e}", file.rel));
        nodes.extend(index.nodes);
        refs.extend(index.refs);
        files.push(file.rel);
    }
    let keys: Vec<NodeKey> = nodes
        .iter()
        .map(|n| NodeKey { id: n.id.clone(), kind: n.kind, name: n.name.clone(), qual_name: n.qual_name.clone(), file: n.file.clone() })
        .collect();
    let edges = resolve::resolve(&keys, &refs, &langs);
    Indexed { nodes, refs, edges, files }
}

impl Indexed {
    /// The node with id `id` (`"<file>::<qual_name>"`). Panics, listing the ids, if none.
    pub fn node(&self, id: &str) -> &Node {
        self.nodes.iter().find(|n| n.id == id).unwrap_or_else(|| {
            let ids: Vec<_> = self.nodes.iter().map(|n| n.id.as_str()).collect();
            panic!("no node {id}; nodes: {ids:#?}")
        })
    }

    pub fn has_node(&self, id: &str) -> bool {
        self.nodes.iter().any(|n| n.id == id)
    }

    /// The confidence of the `kind` edge from node `from` to node `to`, if there is one.
    pub fn edge(&self, kind: EdgeKind, from: &str, to: &str) -> Option<f32> {
        self.edges.iter().find(|e| e.kind == kind && e.from == from && e.to == to).map(|e| e.confidence)
    }

    /// The `calls` edges out of `from`, as (to, confidence), sorted by `to`.
    pub fn calls_from(&self, from: &str) -> Vec<(&str, f32)> {
        let mut calls: Vec<_> =
            self.edges.iter().filter(|e| e.kind == EdgeKind::Calls && e.from == from).map(|e| (e.to.as_str(), e.confidence)).collect();
        calls.sort_by(|a, b| a.0.cmp(b.0));
        calls
    }

    /// Assert the `calls` edge from `from` to `to` exists with confidence `confidence`,
    /// printing every edge out of `from` if not.
    pub fn assert_call(&self, from: &str, to: &str, confidence: f32) {
        assert_eq!(self.edge(EdgeKind::Calls, from, to), Some(confidence), "{from} → {to}; calls from {from}: {:?}", self.calls_from(from));
    }
}
