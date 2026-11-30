//! Go on its fixture repository (`tests/fixtures/go`): symbols and cross-file edges.

mod common;

use nex_context::index::index_repo;
use nex_context::index::resolve::{CONFIDENCE_IMPORT, CONFIDENCE_SAME_FILE, CONFIDENCE_SAME_MODULE, CONFIDENCE_UNIQUE};
use nex_context::lang::Languages;
use nex_context::model::{EdgeKind, NodeKind};
use nex_context::store::{SnapshotStore, Store};

#[test]
fn symbols_have_kinds_signatures_and_docs() {
    use NodeKind::*;
    let ix = common::index_fixture("go");
    for (id, kind, signature, doc) in [
        ("util/util.go::MaxDepth", Constant, "const MaxDepth = 8", Some("MaxDepth is the largest depth.")),
        ("util/util.go::Helper", Function, "func Helper() int", Some("Helper always returns the same number.")),
        ("parser/parser.go::Greeter", Interface, "type Greeter interface", Some("Greeter greets.")),
        ("parser/parser.go::Greeter.Greet", Method, "Greet() string", None),
        ("parser/parser.go::Parser", Struct, "type Parser struct", Some("Parser splits text into words.")),
        ("parser/parser.go::Pair", TypeAlias, "type Pair = [2]int", Some("Pair is two numbers.")),
        ("parser/parser.go::Default", Variable, "var Default = New(\"\")", Some("Default is an empty parser.")),
        ("parser/parser.go::New", Function, "func New(src string) *Parser", Some("New makes a parser over src.")),
        ("parser/parser.go::Parser.Parse", Method, "func (p *Parser) Parse() []string", Some("Parse splits into tokens.")),
        ("parser/parser.go::Parser.nextToken", Method, "func (p *Parser) nextToken(w string) string", None),
        ("parser/parser.go::Parser.Greet", Method, "func (p Parser) Greet() string", Some("Greet says hello.")),
        ("main.go::Run", Function, "func Run(src string) int", Some("Run parses and counts.")),
    ] {
        let n = ix.node(id);
        assert_eq!((n.kind, n.signature.as_str(), n.doc.as_deref()), (kind, signature, doc), "{id}");
    }
    assert!(ix.nodes.iter().all(|n| !n.signature.contains("return")));
    // Locals are not symbols.
    assert!(!ix.has_node("parser/parser.go::limit"));
}

#[test]
fn cross_file_calls_resolve_through_packages_and_imports() {
    let ix = common::index_fixture("go");
    let parse = "parser/parser.go::Parser.Parse";
    // The same package, another file.
    ix.assert_call("util/util.go::Helper", "util/math.go::square", CONFIDENCE_SAME_MODULE);
    ix.assert_call(parse, "util/util.go::Helper", CONFIDENCE_IMPORT);
    ix.assert_call(parse, "parser/parser.go::Parser.nextToken", CONFIDENCE_SAME_FILE);
    // `strings.Join` is external: not util's `Join`.
    assert_eq!(ix.edge(EdgeKind::Calls, parse, "util/math.go::Join"), None);
    ix.assert_call("main.go::Run", "parser/parser.go::New", CONFIDENCE_IMPORT);
    // Through the alias `u`.
    ix.assert_call("main.go::Run", "util/util.go::Helper", CONFIDENCE_IMPORT);
    // `p.Parse()`: a method call on a value, found by name only.
    ix.assert_call("main.go::Run", parse, CONFIDENCE_UNIQUE);
    ix.assert_call("main.go::main", "main.go::Run", CONFIDENCE_SAME_FILE);
    ix.assert_call("parser/parser.go::Default", "parser/parser.go::New", CONFIDENCE_SAME_FILE);
}

#[test]
fn go_mod_keeps_third_party_imports_out_of_the_repository() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("log")).unwrap();
    for (path, contents) in [
        ("go.mod", "module example.com/app\n"),
        ("log/log.go", "package log\n\nfunc Printf() {}\n"),
        (
            "main.go",
            r#"package main

import (
    "github.com/other/log"
    applog "example.com/app/log"
)

func external() { log.Printf() }

func internal() { applog.Printf() }
"#,
        ),
    ] {
        std::fs::write(root.join(path), contents).unwrap();
    }
    // Through the indexer, which resolves with the repository's go.mod.
    let mut store = SnapshotStore::open_in_memory(root).unwrap();
    index_repo(root, &mut store, &Languages::all()).unwrap();
    let calls = |from: &str| -> Vec<(String, f32)> { store.edges_from(from, None, 100).unwrap().into_iter().map(|e| (e.to, e.confidence)).collect() };
    assert_eq!(calls("main.go::internal"), [("log/log.go::Printf".to_string(), CONFIDENCE_IMPORT)]);
    assert!(calls("main.go::external").iter().all(|(_, confidence)| *confidence != CONFIDENCE_IMPORT));
}
