//! Python on its fixture repository (`tests/fixtures/python`): symbols and cross-file edges.

mod common;

use nex_context::index::resolve::{CONFIDENCE_IMPORT, CONFIDENCE_SAME_FILE, CONFIDENCE_UNIQUE};
use nex_context::model::{EdgeKind, NodeKind};

#[test]
fn symbols_have_kinds_signatures_and_docs() {
    let ix = common::index_fixture("python");
    let depth = ix.node("pkg/util.py::MAX_DEPTH");
    assert_eq!(depth.kind, NodeKind::Constant);
    assert_eq!(depth.signature, "MAX_DEPTH = 8");
    assert_eq!(depth.doc.as_deref(), Some("The largest depth."));
    let helper = ix.node("pkg/util.py::helper");
    assert_eq!(helper.kind, NodeKind::Function);
    assert_eq!(helper.signature, "def helper() -> int");
    assert_eq!(helper.doc.as_deref(), Some("Always the same number."));
    let greeter = ix.node("pkg/parser.py::Greeter");
    assert_eq!(greeter.kind, NodeKind::Class);
    assert_eq!(greeter.doc.as_deref(), Some("Something that greets."));
    assert_eq!(ix.node("pkg/parser.py::Greeter.greet").kind, NodeKind::Method);
    let parser = ix.node("pkg/parser.py::Parser");
    assert_eq!(parser.kind, NodeKind::Class);
    assert_eq!(parser.signature, "class Parser(Greeter)");
    assert_eq!(parser.doc.as_deref(), Some("Splits text into words."));
    let parse = ix.node("pkg/parser.py::Parser.parse");
    assert_eq!(parse.kind, NodeKind::Method);
    assert_eq!(parse.signature, "def parse(self) -> list[str]");
    assert_eq!(parse.doc.as_deref(), Some("Split into tokens.\n\nAt most LIMIT of them."));
    let size = ix.node("pkg/parser.py::Parser.size");
    assert_eq!(size.kind, NodeKind::Method);
    assert_eq!(size.signature, "@property def size(self) -> int");
    assert_eq!(ix.node("main.py::run").kind, NodeKind::Function);
    assert_eq!(ix.node("main.py::run").doc.as_deref(), Some("Parse and count."));
    // Locals are not symbols, and no signature runs into a body.
    assert!(!ix.has_node("main.py::p"));
    for node in &ix.nodes {
        assert!(!node.signature.contains("return"), "{}: {}", node.id, node.signature);
    }
}

#[test]
fn cross_file_calls_resolve_through_imports() {
    let ix = common::index_fixture("python");
    let parse = "pkg/parser.py::Parser.parse";
    // `helper()` and `util.helper()`.
    ix.assert_call(parse, "pkg/util.py::helper", CONFIDENCE_IMPORT);
    ix.assert_call(parse, "pkg/parser.py::Parser._next_token", CONFIDENCE_SAME_FILE);
    // `P(src)` and `pkg.parser.Parser(src)`.
    ix.assert_call("main.py::run", "pkg/parser.py::Parser", CONFIDENCE_IMPORT);
    // `p.parse()`: a method call on a value, found by name only.
    ix.assert_call("main.py::run", "pkg/parser.py::Parser.parse", CONFIDENCE_UNIQUE);
    // `os.path.join` is the external `os`.
    assert_eq!(ix.edge(EdgeKind::Calls, "main.py::run", "pkg/util.py::join"), None);
    assert_eq!(ix.edge(EdgeKind::Implements, "pkg/parser.py::Parser", "pkg/parser.py::Greeter"), Some(CONFIDENCE_SAME_FILE));
}
