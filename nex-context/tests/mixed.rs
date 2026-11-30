//! A repository mixing every language indexes without errors and keeps each language's
//! references in that language; files with syntax errors still yield what parses.

mod common;

use nex_context::index::resolve::CONFIDENCE_IMPORT;
use nex_context::model::EdgeKind;

#[test]
fn a_mixed_repository_indexes_every_language() {
    let ix = common::index_fixture("mixed");
    for id in ["py/lib.py::helper", "rs/src/lib.rs::helper", "web/helper.ts::helper", "go/util/util.go::Helper", "web/app.js::main"] {
        assert!(ix.has_node(id), "{id}");
    }
    // Each call reaches its own language's helper through its import, and nothing else.
    assert_eq!(ix.calls_from("py/app.py::main"), [("py/lib.py::helper", CONFIDENCE_IMPORT)]);
    assert_eq!(ix.calls_from("web/app.js::main"), [("web/helper.ts::helper", CONFIDENCE_IMPORT)]);
    assert!(ix.edges.iter().all(|e| e.kind != EdgeKind::Imports));
}

#[test]
fn files_with_syntax_errors_keep_their_parsable_symbols() {
    let ix = common::index_fixture("broken");
    assert_eq!(ix.files.len(), 4);
    for (id, doc) in [
        ("broken.rs::before", "Before the error."),
        ("broken.py::before", "Before the error."),
        ("broken.py::After", "After the error."),
        ("broken.ts::before", "Before the error."),
        ("broken.go::Before", "Before is before the error."),
    ] {
        assert_eq!(ix.node(id).doc.as_deref(), Some(doc), "{id}");
    }
    assert!(ix.has_node("broken.py::After.method"));
    ix.assert_call("broken.py::After.method", "broken.py::before", nex_context::index::resolve::CONFIDENCE_SAME_FILE);
}
