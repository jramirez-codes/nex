//! TypeScript, TSX and JavaScript on their fixture repository (`tests/fixtures/ts`): symbols and
//! cross-file edges.

mod common;

use nex_context::index::resolve::{CONFIDENCE_IMPORT, CONFIDENCE_SAME_FILE, CONFIDENCE_UNIQUE};
use nex_context::model::{EdgeKind, NodeKind};

#[test]
fn symbols_have_kinds_signatures_and_docs() {
    let ix = common::index_fixture("ts");
    let check = |id: &str, kind: NodeKind, signature: &str, doc: Option<&str>| {
        let n = ix.node(id);
        assert_eq!((n.kind, n.signature.as_str(), n.doc.as_deref()), (kind, signature, doc), "{id}");
    };
    check("src/util.ts::MAX_DEPTH", NodeKind::Constant, "const MAX_DEPTH = 8", Some("The largest depth."));
    check("src/util.ts::helper", NodeKind::Function, "function helper(): number", Some("Always the same number."));
    check("src/util.ts::Pair", NodeKind::TypeAlias, "type Pair = [number, number];", None);
    check("src/parser.ts::Greeter", NodeKind::Interface, "interface Greeter", Some("Something that greets."));
    check("src/parser.ts::Greeter.greet", NodeKind::Method, "greet(): string", None);
    check("src/parser.ts::Parser", NodeKind::Class, "class Parser implements Greeter", Some("Splits text into words."));
    check("src/parser.ts::Parser.parse", NodeKind::Method, "parse(): string[]", Some("Split into tokens."));
    check("src/parser.ts::Parser.nextToken", NodeKind::Method, "private nextToken(word: string): string", None);
    check("src/view.tsx::Title", NodeKind::Function, "const Title = (props: { text: string })", Some("A heading."));
    check("src/legacy.js::shout", NodeKind::Function, "function shout(s)", Some("Shouts."));
    assert_eq!(ix.node("src/main.ts::run").kind, NodeKind::Function);
    // Locals are not symbols.
    assert!(!ix.has_node("src/parser.ts::Parser.parse.limit"));
    assert!(!ix.has_node("src/main.ts::run.p"));
    for n in &ix.nodes {
        assert!(!n.signature.contains("return"), "{}: {}", n.id, n.signature);
    }
    let mut ids: Vec<_> = ix.nodes.iter().map(|n| n.id.as_str()).collect();
    ids.sort_unstable();
    assert!(ids.iter().all(|id| !id.ends_with("#2")), "a symbol was captured twice: {ids:#?}");
}

#[test]
fn cross_file_calls_resolve_through_imports() {
    let ix = common::index_fixture("ts");
    let parse = "src/parser.ts::Parser.parse";
    ix.assert_call(parse, "src/util.ts::helper", CONFIDENCE_IMPORT);
    ix.assert_call(parse, "src/parser.ts::Parser.nextToken", CONFIDENCE_SAME_FILE);
    let run = "src/main.ts::run";
    ix.assert_call(run, "src/parser.ts::Parser", CONFIDENCE_IMPORT);
    ix.assert_call(run, "src/legacy.js::shout", CONFIDENCE_IMPORT);
    ix.assert_call(run, "src/view.tsx::render", CONFIDENCE_IMPORT);
    // `p.parse()`: a method call on a value, found by name only.
    ix.assert_call(run, parse, CONFIDENCE_UNIQUE);
    // `path.join`: `path` is not in the index.
    assert_eq!(ix.edge(EdgeKind::Calls, run, "src/util.ts::join"), None);
    ix.assert_call("src/legacy.js::shout", "src/util.ts::helper", CONFIDENCE_IMPORT);
    ix.assert_call("src/view.tsx::render", "src/util.ts::helper", CONFIDENCE_IMPORT);
    ix.assert_call("src/view.tsx::Page", "src/view.tsx::Title", CONFIDENCE_SAME_FILE);
    assert_eq!(ix.edge(EdgeKind::Implements, "src/parser.ts::Parser", "src/parser.ts::Greeter"), Some(CONFIDENCE_SAME_FILE));
}
