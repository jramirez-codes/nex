//! Raw references → edges. A reference names a symbol (and maybe its qualifier); the resolver
//! picks the nodes it most likely means, and says how sure it is.

use crate::model::{Edge, NodeKey, RawRef};

/// The qualifier and name match a node's qualified name exactly (`Parser::new`).
pub const CONFIDENCE_QUALIFIED: f32 = 1.0;
/// One node of that name in the same file.
pub const CONFIDENCE_SAME_FILE: f32 = 0.9;
/// One node of that name in the whole index.
pub const CONFIDENCE_UNIQUE: f32 = 0.7;
/// Several candidates: each gets this divided by their number.
pub const CONFIDENCE_AMBIGUOUS: f32 = 0.5;
/// At most this many candidates get an edge from one ambiguous reference.
pub const MAX_CANDIDATES: usize = 5;

/// Resolve `refs` against every node in the index.
///
/// STUB: resolves nothing until the indexing change fills it in.
pub fn resolve(_nodes: &[NodeKey], _refs: &[RawRef]) -> Vec<Edge> {
    Vec::new()
}
