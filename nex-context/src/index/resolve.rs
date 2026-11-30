//! Raw references → edges. A reference names a symbol (and maybe its qualifier); the resolver
//! picks the nodes it most likely means, and says how sure it is.

use std::collections::{BTreeMap, HashMap};

use crate::model::{Edge, EdgeKind, NodeKey, NodeKind, RawRef};

/// The qualifier and name match a node's qualified name exactly (`Parser::new`).
pub const CONFIDENCE_QUALIFIED: f32 = 1.0;
/// The qualifier names the module (file) a node of that name is in: `util::helper()` and
/// `src/util.rs`'s `helper`.
pub const CONFIDENCE_MODULE: f32 = 0.8;
/// One node of that name in the same file.
pub const CONFIDENCE_SAME_FILE: f32 = 0.9;
/// One node of that name in the whole index.
pub const CONFIDENCE_UNIQUE: f32 = 0.7;
/// Several candidates: each gets this divided by their number.
pub const CONFIDENCE_AMBIGUOUS: f32 = 0.5;
/// At most this many candidates get an edge from one ambiguous reference.
pub const MAX_CANDIDATES: usize = 5;

/// Resolve `refs` against every node in the index.
pub fn resolve(nodes: &[NodeKey], refs: &[RawRef]) -> Vec<Edge> {
    let mut by_name: Index<'_> = HashMap::new();
    let mut by_qual_name: Index<'_> = HashMap::new();
    for node in nodes {
        // Nothing ever targets an impl block or a module.
        if !matches!(node.kind, NodeKind::Impl | NodeKind::Module) {
            by_name.entry(&node.name).or_default().push(node);
            by_qual_name.entry(&node.qual_name).or_default().push(node);
        }
    }

    // One edge per (from, to, kind), in that order, with its highest confidence.
    let mut edges: BTreeMap<(&str, &str, &str), (EdgeKind, f32)> = BTreeMap::new();
    for r in refs {
        for (target, confidence) in targets(r, &by_name, &by_qual_name) {
            if target.id == r.from {
                continue;
            }
            let edge = edges.entry((&r.from, &target.id, r.kind.as_str())).or_insert((r.kind, confidence));
            edge.1 = edge.1.max(confidence);
        }
    }
    edges.into_iter().map(|((from, to, _), (kind, confidence))| Edge { kind, from: from.to_string(), to: to.to_string(), confidence }).collect()
}

type Index<'a> = HashMap<&'a str, Vec<&'a NodeKey>>;

/// Whether a `reference` edge may point at a node of kind `target`.
fn allowed(reference: EdgeKind, target: NodeKind) -> bool {
    use NodeKind::*;
    match reference {
        // A struct or enum is "called" to construct a tuple struct or variant.
        EdgeKind::Calls => matches!(target, Function | Method | Macro | Struct | Enum),
        EdgeKind::Implements => matches!(target, Trait | Interface),
        EdgeKind::References => {
            matches!(target, Struct | Enum | Union | Trait | Interface | Class | TypeAlias | Constant | Static)
        }
    }
}

/// The nodes `r` most likely means, each with its confidence.
fn targets<'a>(r: &RawRef, by_name: &Index<'a>, by_qual_name: &Index<'a>) -> Vec<(&'a NodeKey, f32)> {
    let lookup = |index: &Index<'a>, key: &str| -> Vec<&'a NodeKey> {
        index.get(key).into_iter().flatten().copied().filter(|n| allowed(r.kind, n.kind)).collect()
    };
    let in_file = |candidates: &[&'a NodeKey]| -> Vec<&'a NodeKey> { candidates.iter().copied().filter(|n| n.file == r.file).collect() };

    if let Some(qualifier) = &r.qualifier {
        let last = qualifier.rsplit([':', '.']).next().unwrap_or_default();
        let mut candidates = lookup(by_qual_name, &format!("{last}::{}", r.name));
        candidates.extend(lookup(by_qual_name, &format!("{last}.{}", r.name)));
        match candidates.as_slice() {
            [] => {}
            [only] => return vec![(only, CONFIDENCE_QUALIFIED)],
            _ => {
                return match in_file(&candidates).as_slice() {
                    [only] => vec![(only, CONFIDENCE_QUALIFIED)],
                    _ => ambiguous(candidates),
                };
            }
        }
        // `Self::new`, `crate::f`, `super::f`: the qualifier says nothing more than the bare
        // name does. Any other qualifier that matched no qualified name must at least name the
        // module the node is in; `String::new` never resolves to some unrelated `new`.
        if !matches!(last, "Self" | "self" | "crate" | "super") {
            let candidates: Vec<_> = lookup(by_name, &r.name).into_iter().filter(|n| module_of(&n.file) == Some(last)).collect();
            return match candidates.as_slice() {
                [] => Vec::new(),
                [only] => vec![(only, CONFIDENCE_MODULE)],
                _ => ambiguous(candidates),
            };
        }
    }

    let candidates = lookup(by_name, &r.name);
    let local = in_file(&candidates);
    match (local.as_slice(), candidates.as_slice()) {
        ([only], _) => vec![(only, CONFIDENCE_SAME_FILE)],
        ([], []) => Vec::new(),
        ([], [only]) => vec![(only, CONFIDENCE_UNIQUE)],
        ([], _) => ambiguous(candidates),
        _ => ambiguous(local),
    }
}

/// The module a file is: its stem, or its directory's name for `mod.rs`, `__init__.py`,
/// `index.ts` and the like.
fn module_of(file: &str) -> Option<&str> {
    let mut parts = file.rsplit('/');
    let name = parts.next()?;
    let stem = name.split('.').next()?;
    if matches!(stem, "mod" | "__init__" | "index") { parts.next() } else { Some(stem) }
}

/// The first [`MAX_CANDIDATES`] of `candidates` by id, sharing [`CONFIDENCE_AMBIGUOUS`].
fn ambiguous(mut candidates: Vec<&NodeKey>) -> Vec<(&NodeKey, f32)> {
    candidates.sort_by(|a, b| a.id.cmp(&b.id));
    candidates.truncate(MAX_CANDIDATES);
    let confidence = CONFIDENCE_AMBIGUOUS / candidates.len() as f32;
    candidates.into_iter().map(|n| (n, confidence)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::node_id;

    fn key(file: &str, qual_name: &str, kind: NodeKind) -> NodeKey {
        let name = qual_name.rsplit([':', '.']).next().unwrap().to_string();
        NodeKey { id: node_id(file, qual_name, 0), kind, name, qual_name: qual_name.to_string(), file: file.to_string() }
    }

    fn reference(kind: EdgeKind, name: &str, qualifier: Option<&str>) -> RawRef {
        RawRef { kind, from: "a.rs::main".into(), name: name.into(), qualifier: qualifier.map(String::from), file: "a.rs".into(), line: 1 }
    }

    fn call(name: &str, qualifier: Option<&str>) -> RawRef {
        reference(EdgeKind::Calls, name, qualifier)
    }

    fn found(nodes: &[NodeKey], r: RawRef) -> Vec<(String, f32)> {
        resolve(nodes, &[r]).into_iter().map(|e| (e.to, e.confidence)).collect()
    }

    #[test]
    fn a_qualified_match_is_certain() {
        let nodes = [key("b.rs", "Parser::new", NodeKind::Method), key("a.rs", "Config::new", NodeKind::Method)];
        assert_eq!(found(&nodes, call("new", Some("parser::Parser"))), [("b.rs::Parser::new".into(), CONFIDENCE_QUALIFIED)]);
        let dotted = [key("b.py", "Parser.new", NodeKind::Method)];
        assert_eq!(found(&dotted, call("new", Some("m.Parser"))), [("b.py::Parser.new".into(), CONFIDENCE_QUALIFIED)]);
    }

    #[test]
    fn several_qualified_matches_prefer_the_refs_file() {
        let nodes = [key("a.rs", "P::new", NodeKind::Method), key("b.rs", "P::new", NodeKind::Method)];
        assert_eq!(found(&nodes, call("new", Some("P"))), [("a.rs::P::new".into(), CONFIDENCE_QUALIFIED)]);
        let elsewhere = [key("c.rs", "P::new", NodeKind::Method), key("b.rs", "P::new", NodeKind::Method)];
        let half = CONFIDENCE_AMBIGUOUS / 2.0;
        assert_eq!(found(&elsewhere, call("new", Some("P"))), [("b.rs::P::new".into(), half), ("c.rs::P::new".into(), half)]);
    }

    #[test]
    fn same_file_beats_other_files_and_unique_elsewhere_is_found() {
        let nodes = [key("a.rs", "helper", NodeKind::Function), key("b.rs", "helper", NodeKind::Function)];
        assert_eq!(found(&nodes, call("helper", None)), [("a.rs::helper".into(), CONFIDENCE_SAME_FILE)]);
        assert_eq!(found(&nodes[1..], call("helper", None)), [("b.rs::helper".into(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn ambiguous_matches_share_the_confidence_and_are_capped() {
        let nodes: Vec<_> = (0..7).rev().map(|i| key(&format!("f{i}.rs"), "go", NodeKind::Function)).collect();
        let three = resolve(&nodes[4..], &[call("go", None)]);
        assert_eq!(three.len(), 3);
        assert!(three.iter().all(|e| e.confidence == CONFIDENCE_AMBIGUOUS / 3.0));
        let seven = found(&nodes, call("go", None));
        assert_eq!(seven.len(), MAX_CANDIDATES);
        assert_eq!(seven[0].0, "f0.rs::go");
        assert_eq!(seven[4].0, "f4.rs::go");
        assert!(seven.iter().all(|(_, c)| *c == CONFIDENCE_AMBIGUOUS / MAX_CANDIDATES as f32));
    }

    #[test]
    fn unresolved_and_self_references_make_no_edge() {
        let nodes = [key("a.rs", "main", NodeKind::Function)];
        assert!(found(&nodes, call("nothing", None)).is_empty());
        assert!(found(&nodes, call("main", None)).is_empty());
    }

    #[test]
    fn target_kinds_depend_on_the_reference_kind() {
        let nodes = [key("a.rs", "X", NodeKind::Struct), key("b.rs", "X", NodeKind::Trait)];
        assert_eq!(found(&nodes, reference(EdgeKind::Implements, "X", None)), [("b.rs::X".into(), CONFIDENCE_UNIQUE)]);
        assert!(found(&nodes[..1], reference(EdgeKind::Implements, "X", None)).is_empty());
        let never = [key("a.rs", "X", NodeKind::Impl), key("a.rs", "m", NodeKind::Module)];
        assert!(found(&never, call("X", None)).is_empty());
        assert!(found(&never, reference(EdgeKind::References, "m", None)).is_empty());
    }

    #[test]
    fn duplicate_edges_keep_the_highest_confidence_and_are_sorted() {
        let nodes = [key("b.rs", "P::new", NodeKind::Method), key("b.rs", "a", NodeKind::Function)];
        let edges = resolve(&nodes, &[call("new", None), call("new", Some("P")), call("new", None), call("a", None)]);
        let got: Vec<_> = edges.iter().map(|e| (e.to.as_str(), e.confidence)).collect();
        assert_eq!(got, [("b.rs::P::new", CONFIDENCE_QUALIFIED), ("b.rs::a", CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn an_unmatched_qualifier_never_falls_back_to_any_same_named_symbol() {
        // `String::new()` inside a.rs must not become a call to a.rs's own `Config::new`.
        let nodes = [key("a.rs", "Config::new", NodeKind::Method), key("b.rs", "new", NodeKind::Function)];
        assert!(found(&nodes, call("new", Some("String"))).is_empty());
        assert!(found(&nodes, call("new", Some("std::string::String"))).is_empty());
    }

    #[test]
    fn a_qualifier_naming_the_module_resolves_into_that_file() {
        let nodes = [
            key("src/util.rs", "helper", NodeKind::Function),
            key("src/other.rs", "helper", NodeKind::Function),
            key("src/net/mod.rs", "connect", NodeKind::Function),
        ];
        assert_eq!(found(&nodes, call("helper", Some("util"))), [("src/util.rs::helper".to_string(), CONFIDENCE_MODULE)]);
        assert_eq!(found(&nodes, call("helper", Some("crate::util"))), [("src/util.rs::helper".to_string(), CONFIDENCE_MODULE)]);
        assert_eq!(found(&nodes, call("connect", Some("net"))), [("src/net/mod.rs::connect".to_string(), CONFIDENCE_MODULE)]);
        assert!(found(&nodes, call("helper", Some("nope"))).is_empty());
    }

    #[test]
    fn self_crate_and_super_qualifiers_resolve_like_a_bare_name() {
        let nodes = [key("a.rs", "Config::new", NodeKind::Method), key("b.rs", "helper", NodeKind::Function)];
        assert_eq!(found(&nodes, call("new", Some("Self"))), [("a.rs::Config::new".to_string(), CONFIDENCE_SAME_FILE)]);
        assert_eq!(found(&nodes, call("helper", Some("crate"))), [("b.rs::helper".to_string(), CONFIDENCE_UNIQUE)]);
        assert_eq!(found(&nodes, call("helper", Some("super"))), [("b.rs::helper".to_string(), CONFIDENCE_UNIQUE)]);
    }
}
