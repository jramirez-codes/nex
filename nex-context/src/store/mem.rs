//! [`MemIndex`]: a [`Snapshot`] with the lookup indexes the `Store` queries need (by path, id,
//! name, qualified name and file; edge adjacency both ways), and the pure functions that change a
//! snapshot ([`apply_to`], [`replace_edges_in`]). No I/O.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, OnceLock};

use crate::index::resolve::{self, Changes, RESOLVER_VERSION};
use crate::lang::Languages;
use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node};
use crate::store::format::Snapshot;
use crate::store::{NodeEntry, StoreCounts};

/// A snapshot and its lookup indexes. Immutable: a change builds a new one.
#[derive(Debug, Default)]
pub struct MemIndex {
    snap: Snapshot,
    /// File path to its position in `snap.files`.
    by_path: HashMap<Arc<str>, usize>,
    /// Node id to its position in `snap.nodes`.
    by_id: HashMap<Arc<str>, usize>,
    /// Node name to positions in `snap.nodes`.
    by_name: Positions,
    /// Qualified name to positions in `snap.nodes`.
    by_qual: Positions,
    /// File path to positions in `snap.nodes`, in source order.
    by_file: Positions,
    /// Edge `from` to positions in `snap.edges`, highest confidence first.
    out_edges: Positions,
    /// Edge `to` to positions in `snap.edges`, highest confidence first.
    in_edges: Positions,
    /// The lowercased name and qualified name of each node, in the order of `snap.nodes`;
    /// filled by the first [`MemIndex::scan_nodes`].
    lower: OnceLock<Vec<(Box<str>, Box<str>)>>,
}

/// A key to positions in one of the snapshot's lists.
type Positions = HashMap<Arc<str>, Vec<usize>>;

/// Add position `i` under `key`. A new key is stored as the `Arc` `shared` returns, if any
/// (another map's key of the same text), else as a new one.
fn push_position(map: &mut Positions, key: &str, i: usize, shared: impl FnOnce() -> Option<Arc<str>>) {
    match map.get_mut(key) {
        Some(list) => list.push(i),
        None => {
            map.insert(shared().unwrap_or_else(|| key.into()), vec![i]);
        }
    }
}

/// `map`'s own `Arc` of `key`.
fn key_of<V>(map: &HashMap<Arc<str>, V>, key: &str) -> Option<Arc<str>> {
    map.get_key_value(key).map(|(k, _)| k.clone())
}

impl MemIndex {
    /// Build the indexes over `snap`.
    pub fn new(snap: Snapshot) -> MemIndex {
        let by_path: HashMap<Arc<str>, usize> = snap.files.iter().enumerate().map(|(i, f)| (f.path.as_str().into(), i)).collect();
        let mut by_id: HashMap<Arc<str>, usize> = HashMap::with_capacity(snap.nodes.len());
        let (mut by_name, mut by_qual, mut by_file) = (Positions::new(), Positions::new(), Positions::new());
        for (i, n) in snap.nodes.iter().enumerate() {
            by_id.insert(n.id.as_str().into(), i);
            push_position(&mut by_name, &n.name, i, || None);
            push_position(&mut by_qual, &n.qual_name, i, || key_of(&by_name, &n.qual_name));
            push_position(&mut by_file, &n.file, i, || key_of(&by_path, &n.file));
        }
        for list in by_file.values_mut() {
            list.sort_by_key(|&i| (snap.nodes[i].span.start_byte, &snap.nodes[i].id));
        }
        let (mut out_edges, mut in_edges) = (Positions::new(), Positions::new());
        for (i, e) in snap.edges.iter().enumerate() {
            push_position(&mut out_edges, &e.from, i, || key_of(&by_id, &e.from));
            push_position(&mut in_edges, &e.to, i, || key_of(&out_edges, &e.to).or_else(|| key_of(&by_id, &e.to)));
        }
        for list in out_edges.values_mut().chain(in_edges.values_mut()) {
            list.sort_by(|&a, &b| {
                let (a, b) = (&snap.edges[a], &snap.edges[b]);
                b.confidence.total_cmp(&a.confidence).then_with(|| (&a.from, &a.to).cmp(&(&b.from, &b.to)))
            });
        }
        MemIndex { snap, by_path, by_id, by_name, by_qual, by_file, out_edges, in_edges, lower: OnceLock::new() }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }

    pub fn into_snapshot(self) -> Snapshot {
        self.snap
    }

    pub fn edges_stale(&self) -> bool {
        self.snap.edges_stale || resolver_outdated(&self.snap)
    }

    /// Whether the Go modules of the repository at `root` differ from those the edges were
    /// resolved with (a go.mod was added, removed or edited).
    pub fn go_modules_changed(&self, root: &Path) -> bool {
        go_modules_of(&self.snap, root) != self.snap.go_modules
    }

    pub fn file_records(&self) -> HashMap<String, FileRecord> {
        self.snap.files.iter().map(|f| (f.path.clone(), f.clone())).collect()
    }

    #[cfg(test)]
    pub fn raw_refs(&self) -> Vec<crate::model::RawRef> {
        self.snap.refs.clone()
    }

    pub fn counts(&self) -> StoreCounts {
        StoreCounts { files: self.snap.files.len(), nodes: self.snap.nodes.len(), edges: self.snap.edges.len() }
    }

    pub fn files(&self, prefix: Option<&str>, offset: usize, limit: usize) -> Vec<FileRecord> {
        let prefix = prefix.unwrap_or("");
        self.snap.files.iter().filter(|f| f.path.starts_with(prefix)).skip(offset).take(limit).cloned().collect()
    }

    pub fn file(&self, path: &str) -> Option<FileRecord> {
        self.by_path.get(path).map(|&i| self.snap.files[i].clone())
    }

    pub fn nodes_in_file(&self, path: &str) -> Vec<Node> {
        self.by_file.get(path).into_iter().flatten().map(|&i| self.snap.nodes[i].clone()).collect()
    }

    pub fn node(&self, id: &str) -> Option<Node> {
        self.by_id.get(id).map(|&i| self.snap.nodes[i].clone())
    }

    pub fn nodes_named(&self, name: &str, file: Option<&str>, limit: usize) -> Vec<Node> {
        let mut found: Vec<&Node> = [&self.by_name, &self.by_qual]
            .into_iter()
            .filter_map(|index| index.get(name))
            .flatten()
            .map(|&i| &self.snap.nodes[i])
            .filter(|n| file.is_none_or(|f| n.file == f))
            .collect();
        found.sort_by(|a, b| a.id.cmp(&b.id));
        // A node whose name and qualified name are both `name` is in both lists.
        found.dedup_by(|a, b| a.id == b.id);
        found.into_iter().take(limit).cloned().collect()
    }

    /// Call `visit` with every node.
    pub fn scan_nodes(&self, visit: &mut dyn FnMut(NodeEntry<'_>)) {
        let lower = self.lower.get_or_init(|| {
            self.snap.nodes.iter().map(|n| (n.name.to_lowercase().into_boxed_str(), n.qual_name.to_lowercase().into_boxed_str())).collect()
        });
        for (node, (name_lower, qual_lower)) in self.snap.nodes.iter().zip(lower) {
            visit(NodeEntry { node, name_lower, qual_lower });
        }
    }

    pub fn edges_to(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Vec<Edge> {
        self.adjacent(&self.in_edges, id, kind, limit)
    }

    pub fn edges_from(&self, id: &str, kind: Option<EdgeKind>, limit: usize) -> Vec<Edge> {
        self.adjacent(&self.out_edges, id, kind, limit)
    }

    /// The edges `index` lists for `id`, of `kind` if given, at most `limit`.
    fn adjacent(&self, index: &Positions, id: &str, kind: Option<EdgeKind>, limit: usize) -> Vec<Edge> {
        index.get(id).into_iter().flatten().map(|&i| &self.snap.edges[i]).filter(|e| kind.is_none_or(|k| e.kind == k)).take(limit).cloned().collect()
    }
}

/// `Store::apply` on a snapshot: replace what is stored for each of `upserts`' files, drop
/// `removals`, set `edges_stale` and bump `generation`. Edges are left alone.
pub fn apply_to(snap: &mut Snapshot, upserts: &[FileIndex], removals: &[String]) {
    let gone: HashSet<&str> =
        upserts.iter().filter_map(|u| u.file.as_ref().map(|f| f.path.as_str())).chain(removals.iter().map(String::as_str)).collect();
    snap.files.retain(|f| !gone.contains(f.path.as_str()));
    snap.nodes.retain(|n| !gone.contains(n.file.as_str()));
    snap.refs.retain(|r| !gone.contains(r.file.as_str()));

    let mut positions: HashMap<String, usize> = snap.nodes.iter().enumerate().map(|(i, n)| (n.id.clone(), i)).collect();
    for upsert in upserts {
        snap.files.extend(upsert.file.clone());
        for node in &upsert.nodes {
            match positions.get(&node.id) {
                Some(&i) => snap.nodes[i] = node.clone(),
                None => {
                    positions.insert(node.id.clone(), snap.nodes.len());
                    snap.nodes.push(node.clone());
                }
            }
        }
        snap.refs.extend_from_slice(&upsert.refs);
    }

    // Stable, so the last record pushed for a path ends its run; that one is kept.
    snap.files.sort_by(|a, b| a.path.cmp(&b.path));
    snap.files.dedup_by(|later, kept| {
        let same = later.path == kept.path;
        if same {
            std::mem::swap(later, kept);
        }
        same
    });

    snap.edges_stale = true;
    snap.generation += 1;
}

/// `Store::apply_and_resolve` on a snapshot of the repository at `root`: [`apply_to`], then the
/// edges resolved again (only those the change can affect, unless they were stale, the Go
/// modules changed, or another resolver version made them) and marked current.
pub fn apply_and_resolve_to(snap: &mut Snapshot, root: &Path, upserts: &[FileIndex], removals: &[String], langs: &Languages) {
    let mut changes = changes_of(snap, upserts, removals);
    apply_to(snap, upserts, removals);
    changes.go_modules = go_modules_of(snap, root);
    if changes.go_modules != snap.go_modules {
        changes.full = true;
        snap.go_modules = changes.go_modules.clone();
    }
    let old = std::mem::take(&mut snap.edges);
    snap.edges = resolve::resolve_changed(&snap.nodes, &snap.refs, old, &changes, langs);
    snap.edges_stale = false;
    snap.resolver_version = RESOLVER_VERSION;
}

/// Whether another version of the resolver than the running code's made `snap`'s edges. An
/// index with nothing to resolve (no references, no edges) isn't outdated, so an empty or new
/// store isn't written to for nothing.
fn resolver_outdated(snap: &Snapshot) -> bool {
    snap.resolver_version != RESOLVER_VERSION && !(snap.refs.is_empty() && snap.edges.is_empty())
}

/// What applying `upserts` and `removals` to `snap` changes, for the resolver.
fn changes_of(snap: &Snapshot, upserts: &[FileIndex], removals: &[String]) -> Changes {
    let mut files: HashSet<String> = removals.iter().cloned().collect();
    for upsert in upserts {
        files.extend(upsert.file.iter().map(|f| f.path.clone()));
        files.extend(upsert.nodes.iter().map(|n| n.file.clone()));
        files.extend(upsert.refs.iter().map(|r| r.file.clone()));
    }
    let mut names = HashSet::new();
    // Which of the touched files have nodes or references, before and after: the resolver
    // knows only those files, so a change there changes what modules resolve to.
    let mut before: HashSet<&str> = HashSet::new();
    for n in snap.nodes.iter().filter(|n| files.contains(&n.file)) {
        names.insert(n.name.clone());
        before.insert(&n.file);
    }
    before.extend(snap.refs.iter().filter(|r| files.contains(&r.file)).map(|r| r.file.as_str()));
    let mut after: HashSet<&str> = HashSet::new();
    for upsert in upserts {
        names.extend(upsert.nodes.iter().map(|n| n.name.clone()));
        after.extend(upsert.nodes.iter().map(|n| n.file.as_str()));
        after.extend(upsert.refs.iter().map(|r| r.file.as_str()));
    }
    let full = snap.edges_stale || resolver_outdated(snap) || before != after;
    Changes { full, files, names, go_modules: Vec::new() }
}

/// The Go modules of the repository at `root` as `snap`'s files see them now (go.mod files are
/// read from disk).
pub fn go_modules_of(snap: &Snapshot, root: &Path) -> Vec<(String, String)> {
    resolve::go_modules(root, snap.nodes.iter().map(|n| n.file.as_str()).chain(snap.refs.iter().map(|r| r.file.as_str())))
}

/// `Store::replace_edges` on a snapshot: replace every edge with `edges` and clear
/// `edges_stale`.
pub fn replace_edges_in(snap: &mut Snapshot, edges: &[Edge]) {
    snap.edges = edges.to_vec();
    snap.edges_stale = false;
    snap.resolver_version = RESOLVER_VERSION;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{NodeKind, RawRef, Span, node_id};

    fn node(file: &str, qual: &str, kind: NodeKind, start: u32) -> Node {
        let name = qual.rsplit("::").next().unwrap().to_string();
        Node {
            id: node_id(file, qual, 0),
            kind,
            name,
            qual_name: qual.to_string(),
            file: file.to_string(),
            span: Span { start_line: start, end_line: start + 2, start_byte: start * 10, end_byte: start * 10 + 20 },
            signature: format!("fn {qual}()"),
            doc: Some("Docs.".into()),
        }
    }

    fn file(path: &str, hash: &str, nodes: Vec<Node>) -> FileIndex {
        FileIndex {
            file: Some(FileRecord {
                path: path.into(),
                lang: "rust".into(),
                hash: hash.into(),
                extractor: "x1".into(),
                bytes: 100,
                lines: 10,
                tokens: 25,
            }),
            nodes,
            refs: vec![RawRef {
                kind: EdgeKind::Calls,
                from: node_id(path, "main", 0),
                name: "helper".into(),
                qualifier: None,
                file: path.into(),
                line: 2,
            }],
        }
    }

    fn edge(from: &str, to: &str, confidence: f32) -> Edge {
        Edge { kind: EdgeKind::Calls, from: from.into(), to: to.into(), confidence }
    }

    fn index(snap: &Snapshot) -> MemIndex {
        MemIndex::new(snap.clone())
    }

    #[test]
    fn apply_replaces_a_files_rows_and_removes_others() {
        let mut snap = Snapshot::default();
        apply_to(
            &mut snap,
            &[
                file("src/a.rs", "h1", vec![node("src/a.rs", "main", NodeKind::Function, 1)]),
                file("src/b.rs", "h2", vec![node("src/b.rs", "helper", NodeKind::Function, 1)]),
            ],
            &[],
        );
        let s = index(&snap);
        assert_eq!(s.counts(), StoreCounts { files: 2, nodes: 2, edges: 0 });
        assert_eq!(s.raw_refs().len(), 2);

        // Reindexing a.rs replaces its rows; removing b.rs drops all of its.
        apply_to(
            &mut snap,
            &[file("src/a.rs", "h3", vec![node("src/a.rs", "main", NodeKind::Function, 1), node("src/a.rs", "Foo::new", NodeKind::Method, 5)])],
            &["src/b.rs".to_string()],
        );
        let s = index(&snap);
        let records = s.file_records();
        assert_eq!(records.len(), 1);
        assert_eq!(records["src/a.rs"].hash, "h3");
        assert_eq!(records["src/a.rs"].extractor, "x1");
        assert_eq!(s.counts().nodes, 2);
        assert_eq!(s.raw_refs().len(), 1);
        let names: Vec<_> = s.nodes_in_file("src/a.rs").into_iter().map(|n| n.qual_name).collect();
        assert_eq!(names, ["main", "Foo::new"]);
    }

    #[test]
    fn lookups() {
        let mut snap = Snapshot::default();
        apply_to(
            &mut snap,
            &[file(
                "src/a.rs",
                "h",
                vec![
                    node("src/a.rs", "Foo", NodeKind::Struct, 1),
                    node("src/a.rs", "Foo::new", NodeKind::Method, 5),
                    node("src/a.rs", "foo_100%", NodeKind::Function, 9),
                ],
            )],
            &[],
        );
        let s = index(&snap);
        let n = s.node("src/a.rs::Foo::new").unwrap();
        assert_eq!(n.kind, NodeKind::Method);
        assert_eq!(n.span.start_line, 5);
        assert_eq!(n.doc.as_deref(), Some("Docs."));
        assert!(s.node("nope").is_none());
        assert_eq!(s.nodes_named("new", None, 10).len(), 1);
        assert_eq!(s.nodes_named("Foo::new", None, 10).len(), 1);
        // Name and qualified name both match, yet it is listed once.
        assert_eq!(s.nodes_named("Foo", None, 10).len(), 1);
        // Twice: the first scan fills the lowercase names, the second reads them back.
        for _ in 0..2 {
            let mut lower = Vec::new();
            s.scan_nodes(&mut |e| lower.push((e.node.qual_name.clone(), e.name_lower.to_string(), e.qual_lower.to_string())));
            lower.sort();
            let expected = [("Foo", "foo", "foo"), ("Foo::new", "new", "foo::new"), ("foo_100%", "foo_100%", "foo_100%")];
            assert_eq!(lower, expected.map(|(q, n, l)| (q.to_string(), n.to_string(), l.to_string())));
        }
        assert_eq!(s.files(Some("src/"), 0, 10).len(), 1);
        assert_eq!(s.files(Some("lib/"), 0, 10).len(), 0);
        assert_eq!(s.file("src/a.rs").unwrap().hash, "h");
    }

    #[test]
    fn edges_are_replaced_and_found_both_ways() {
        let mut snap = Snapshot::default();
        replace_edges_in(&mut snap, &[edge("a", "b", 0.5), edge("c", "b", 0.9), edge("a", "d", 1.0)]);
        let s = index(&snap);
        let to_b = s.edges_to("b", None, 10);
        assert_eq!(to_b.iter().map(|e| e.from.as_str()).collect::<Vec<_>>(), ["c", "a"]);
        assert_eq!(s.edges_from("a", Some(EdgeKind::Calls), 10).len(), 2);
        assert_eq!(s.edges_from("a", Some(EdgeKind::Implements), 10).len(), 0);
        replace_edges_in(&mut snap, &[edge("x", "y", 1.0)]);
        assert_eq!(index(&snap).counts().edges, 1);
    }

    #[test]
    fn edges_are_stale_from_apply_until_replace_edges() {
        let mut snap = Snapshot::default();
        assert!(!index(&snap).edges_stale());
        apply_to(&mut snap, &[file("src/a.rs", "h", vec![])], &[]);
        assert!(index(&snap).edges_stale());
        replace_edges_in(&mut snap, &[]);
        assert!(!index(&snap).edges_stale());
    }

    #[test]
    fn nodes_named_filters_by_file_before_the_limit() {
        let mut snap = Snapshot::default();
        apply_to(
            &mut snap,
            &[
                file("src/a.rs", "h", vec![node("src/a.rs", "new", NodeKind::Function, 1)]),
                file("src/b.rs", "h", vec![node("src/b.rs", "new", NodeKind::Function, 1)]),
            ],
            &[],
        );
        let s = index(&snap);
        let found = s.nodes_named("new", Some("src/b.rs"), 1);
        assert_eq!(found.iter().map(|n| n.file.as_str()).collect::<Vec<_>>(), ["src/b.rs"]);
        assert_eq!(s.nodes_named("new", None, 10).len(), 2);
    }

    #[test]
    fn apply_bumps_the_generation() {
        let mut snap = Snapshot::default();
        assert_eq!(snap.generation, 0);
        apply_to(&mut snap, &[file("a.rs", "h", vec![])], &[]);
        assert_eq!(snap.generation, 1);
        apply_to(&mut snap, &[], &["a.rs".to_string()]);
        assert_eq!(snap.generation, 2);
        replace_edges_in(&mut snap, &[]);
        assert_eq!(snap.generation, 2);
    }

    #[test]
    fn apply_keeps_edges() {
        let mut snap = Snapshot::default();
        replace_edges_in(&mut snap, &[edge("a", "b", 1.0)]);
        apply_to(&mut snap, &[file("a.rs", "h", vec![])], &[]);
        assert_eq!(snap.edges, [edge("a", "b", 1.0)]);
    }

    #[test]
    fn files_are_sorted_and_unique() {
        let mut snap = Snapshot::default();
        for (path, hash) in [("b.rs", "h1"), ("a.rs", "h2"), ("b.rs", "h3")] {
            apply_to(&mut snap, &[file(path, hash, vec![])], &[]);
        }
        let found: Vec<_> = index(&snap).files(None, 0, 10).into_iter().map(|f| (f.path, f.hash)).collect();
        assert_eq!(found, [("a.rs".to_string(), "h2".to_string()), ("b.rs".to_string(), "h3".to_string())]);
    }

    #[test]
    fn nodes_in_file_is_in_source_order() {
        let mut snap = Snapshot::default();
        let nodes = [("a", 9), ("b", 1), ("c", 5)].map(|(q, start)| node("a.rs", q, NodeKind::Function, start));
        apply_to(&mut snap, &[file("a.rs", "h", nodes.to_vec())], &[]);
        let names: Vec<_> = index(&snap).nodes_in_file("a.rs").into_iter().map(|n| n.name).collect();
        assert_eq!(names, ["b", "c", "a"]);
    }

    #[test]
    fn edges_filter_by_kind_and_limit() {
        let mut snap = Snapshot::default();
        let implements = Edge { kind: EdgeKind::Implements, ..edge("c", "b", 0.7) };
        replace_edges_in(&mut snap, &[edge("a", "b", 0.5), implements.clone(), edge("d", "b", 0.9)]);
        let s = index(&snap);
        assert_eq!(s.edges_to("b", None, 1), [edge("d", "b", 0.9)]);
        assert_eq!(s.edges_to("b", Some(EdgeKind::Implements), 10), [implements]);
        assert_eq!(s.edges_to("b", Some(EdgeKind::Calls), 1), [edge("d", "b", 0.9)]);
    }

    #[test]
    fn an_index_with_nothing_to_resolve_is_not_stale() {
        let mut snap = Snapshot::default();
        assert_ne!(snap.resolver_version, RESOLVER_VERSION);
        assert!(!index(&snap).edges_stale());
        // Once there are edges, those of no known resolver are.
        snap.edges = vec![edge("a", "b", 1.0)];
        assert!(index(&snap).edges_stale());
    }

    #[test]
    fn default_index_is_empty() {
        let s = MemIndex::default();
        assert_eq!(s.counts(), StoreCounts::default());
        assert!(!s.edges_stale());
        assert!(s.file_records().is_empty());
        assert!(s.raw_refs().is_empty());
        assert!(s.files(None, 0, 10).is_empty());
        assert!(s.file("a.rs").is_none());
        assert!(s.nodes_in_file("a.rs").is_empty());
        assert!(s.node("a").is_none());
        assert!(s.nodes_named("a", None, 10).is_empty());
        s.scan_nodes(&mut |e| panic!("a node in an empty index: {:?}", e.node));
        assert!(s.edges_to("a", None, 10).is_empty());
        assert!(s.edges_from("a", None, 10).is_empty());
    }
}
