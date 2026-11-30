//! What surrounds a symbol being edited: its callers, its callees and the types it uses.

use std::collections::HashSet;

use crate::Result;
use crate::model::{Edge, EdgeKind, Node};
use crate::query::MAX_EDGES;
use crate::store::Store;

/// One neighbour of a symbol: how the node relates to it, how sure the index is of that, and
/// the node.
pub type Neighbour = (&'static str, f32, Node);

/// Add one `relation` group to `out`: the node at the `end` of each edge that passes `keep`,
/// each node once, by confidence (highest first) and then id. Edges to missing nodes are skipped.
fn add_group(
    store: &dyn Store,
    out: &mut Vec<Neighbour>,
    relation: &'static str,
    mut edges: Vec<Edge>,
    end: fn(&Edge) -> &str,
    keep: fn(&Node) -> bool,
) -> Result<()> {
    edges.sort_by(|a, b| b.confidence.total_cmp(&a.confidence).then_with(|| end(a).cmp(end(b))));
    let mut seen = HashSet::new();
    for edge in &edges {
        if !seen.insert(end(edge)) {
            continue;
        }
        let Some(node) = store.node(end(edge))? else { continue };
        if keep(&node) {
            out.push((relation, edge.confidence, node));
        }
    }
    Ok(())
}

/// The callers of `node`, then its callees, then the types it references or implements.
pub fn neighbours(store: &dyn Store, node: &Node) -> Result<Vec<Neighbour>> {
    let mut out = Vec::new();
    let callers = store.edges_to(&node.id, Some(EdgeKind::Calls), MAX_EDGES)?;
    add_group(store, &mut out, "caller", callers, |e| &e.from, |_| true)?;
    let callees = store.edges_from(&node.id, Some(EdgeKind::Calls), MAX_EDGES)?;
    add_group(store, &mut out, "callee", callees, |e| &e.to, |_| true)?;
    let mut uses = store.edges_from(&node.id, None, MAX_EDGES)?;
    uses.retain(|e| matches!(e.kind, EdgeKind::References | EdgeKind::Implements));
    add_group(store, &mut out, "type", uses, |e| &e.to, |n: &Node| n.kind.is_type())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::test_support::fixture;

    #[test]
    fn neighbours_lists_callers_callees_then_types() {
        let (_dir, store) = fixture();
        let node = store.node("src/parser.rs::Parser::parse").unwrap().unwrap();
        let found = neighbours(&store, &node).unwrap();
        let got: Vec<_> = found.iter().map(|(relation, _, n)| (*relation, n.id.as_str())).collect();
        for pair in [
            ("caller", "src/lib.rs::run"),
            ("caller", "src/parser.rs::Parser::next_token"),
            ("callee", "src/parser.rs::Parser::next_token"),
            ("callee", "src/util.rs::helper"),
            ("type", "src/parser.rs::Token"),
        ] {
            assert!(got.contains(&pair), "{pair:?} in {got:?}");
        }
        let rank = |relation: &str| ["caller", "callee", "type"].iter().position(|r| *r == relation).unwrap();
        assert!(got.windows(2).all(|w| rank(w[0].0) <= rank(w[1].0)), "{got:?}");
        assert!(found.windows(2).filter(|w| w[0].0 == w[1].0).all(|w| w[0].1 >= w[1].1));
    }
}
