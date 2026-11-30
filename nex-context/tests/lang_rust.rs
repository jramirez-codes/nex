//! Rust on its fixture repository (`tests/fixtures/rust`): symbols and cross-file edges.

mod common;

use nex_context::index::resolve::{CONFIDENCE_IMPORT, CONFIDENCE_SAME_FILE, CONFIDENCE_UNIQUE};
use nex_context::model::{EdgeKind, NodeKind};

#[test]
fn symbols_have_kinds_signatures_and_docs() {
    let ix = common::index_fixture("rust");
    let new = ix.node("src/lib.rs::Config::new");
    assert_eq!(new.kind, NodeKind::Method);
    assert_eq!(new.signature, "pub fn new(name: &str) -> Self");
    assert_eq!(new.doc.as_deref(), Some("A config with defaults."));
    assert_eq!(ix.node("src/util.rs::MAX_DEPTH").kind, NodeKind::Constant);
    assert_eq!(ix.node("src/util.rs::Pair").kind, NodeKind::TypeAlias);
    assert_eq!(ix.node("src/lib.rs::Greeter").kind, NodeKind::Trait);
}

#[test]
fn cross_file_calls_resolve_through_paths_and_uses() {
    let ix = common::index_fixture("rust");
    // `util::helper()`: a path naming src/util.rs.
    ix.assert_call("src/lib.rs::Config::new", "src/util.rs::helper", CONFIDENCE_IMPORT);
    // `parser::Parser::new(src)`.
    ix.assert_call("src/lib.rs::run", "src/parser.rs::Parser::new", CONFIDENCE_IMPORT);
    // `p.parse()`: a method call on a value, found by name only.
    ix.assert_call("src/lib.rs::run", "src/parser.rs::Parser::parse", CONFIDENCE_UNIQUE);
    // `use crate::util::helper;` then `helper()`.
    ix.assert_call("src/parser.rs::Parser::parse", "src/util.rs::helper", CONFIDENCE_IMPORT);
    ix.assert_call("src/parser.rs::Parser::parse", "src/parser.rs::Parser::next_token", CONFIDENCE_SAME_FILE);
    // `use crate::Greeter;` then `impl Greeter for Parser`.
    assert_eq!(ix.edge(EdgeKind::Implements, "src/parser.rs::Parser#3", "src/lib.rs::Greeter"), Some(CONFIDENCE_IMPORT));
}
