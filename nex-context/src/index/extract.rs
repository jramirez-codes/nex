//! One file → [`FileIndex`]: parse it with its language's grammar, run its tags query, and turn
//! the captures into nodes (nested into qualified names by their byte ranges) and raw references,
//! plus the file's imports (the language's `imports` hook) as raw references of kind `imports`.
//! A tags query is compiled once per process ([`query_for`]), and each thread reuses one parser.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::{Mutex, OnceLock, PoisonError};

use tree_sitter::StreamingIterator;

use crate::lang::Language;
use crate::model::{EdgeKind, FileIndex, FileRecord, Node, NodeKind, RawRef, Span, node_id};
use crate::savings::Tokenizer;
use crate::savings::tokenizer::Cl100k;
use crate::{Error, Result};

/// Bump when extraction changes (this file, the shared hooks in `lang/common.rs`, a language's
/// `signature`, `doc` or `imports` hook): every file is then extracted again, even unchanged
/// ones.
pub const EXTRACTOR_VERSION: u32 = 3;

/// What extracts a file of `lang`: [`EXTRACTOR_VERSION`] and the language's tags query, hashed.
/// Stored with each file, so a file is extracted again when its language's query changes.
pub fn extractor_fingerprint(lang: &dyn Language) -> String {
    let mut h = blake3::Hasher::new();
    h.update(&EXTRACTOR_VERSION.to_le_bytes());
    h.update(lang.id().as_bytes());
    h.update(&[0]);
    h.update(lang.tags_query().as_bytes());
    h.finalize().to_hex()[..16].to_string()
}

/// The record of a file of `lang` with contents `src`, as extraction stores it. Its `tokens` are
/// counted with [`Cl100k`], the tokenizer the savings ledger credits whole files with.
pub fn file_record(rel: &str, src: &[u8], lang: &dyn Language) -> FileRecord {
    let newlines = src.iter().filter(|&&b| b == b'\n').count();
    let unterminated = src.last().is_some_and(|&b| b != b'\n');
    FileRecord {
        path: rel.to_string(),
        lang: lang.id().to_string(),
        hash: content_hash(src),
        extractor: extractor_fingerprint(lang),
        bytes: src.len() as u64,
        lines: (newlines + usize::from(unterminated)) as u32,
        tokens: Cl100k.count(&String::from_utf8_lossy(src)) as u64,
    }
}

/// blake3 of `src`, hex.
pub fn content_hash(src: &[u8]) -> String {
    blake3::hash(src).to_hex().to_string()
}

/// `lang`'s tags query, compiled the first time it is asked for and kept for the life of the
/// process. Cached by [`extractor_fingerprint`], so another query for a language gets its own.
pub fn query_for(lang: &dyn Language) -> Result<&'static tree_sitter::Query> {
    static QUERIES: OnceLock<Mutex<HashMap<String, &'static tree_sitter::Query>>> = OnceLock::new();
    let queries = QUERIES.get_or_init(Mutex::default);
    let key = extractor_fingerprint(lang);
    if let Some(&query) = queries.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
        return Ok(query);
    }
    // Compiled without the lock, so other languages' files don't wait. If two threads compile the
    // same query, the first one stored wins.
    let query = tree_sitter::Query::new(&lang.grammar(), lang.tags_query()).map_err(|e| Error::Query { lang: lang.id(), msg: e.to_string() })?;
    Ok(queries.lock().unwrap_or_else(PoisonError::into_inner).entry(key).or_insert_with(|| Box::leak(Box::new(query))))
}

/// Extract the file at repository-relative path `rel` with contents `src`.
pub fn extract(rel: &str, src: &[u8], lang: &dyn Language) -> Result<FileIndex> {
    extract_with_query(rel, src, lang, query_for(lang)?)
}

thread_local! {
    /// This thread's parser, set to each file's language in turn.
    static PARSER: RefCell<tree_sitter::Parser> = RefCell::new(tree_sitter::Parser::new());
}

/// Parse `src`, the contents of `rel`, with `lang`'s grammar.
fn parse(rel: &str, src: &[u8], lang: &dyn Language) -> Result<tree_sitter::Tree> {
    PARSER.with_borrow_mut(|parser| {
        parser.set_language(&lang.grammar()).map_err(|e| Error::Query { lang: lang.id(), msg: e.to_string() })?;
        parser.parse(src, None).ok_or_else(|| Error::Parse { path: rel.into(), msg: "parser returned no tree".into() })
    })
}

/// The name a definition is known by, from its `@name` capture. Usually that is already a bare
/// identifier; for a type standing in as a name (Rust's `impl … for &'a mut crate::x::Foo<T>`)
/// it is the type's own name, `Foo`: generics, references, lifetimes, `mut`/`dyn` and the path
/// are cut.
pub fn definition_name(text: &str) -> String {
    let mut s = text.split('<').next().unwrap_or_default().trim();
    loop {
        let before = s;
        s = s.trim_start_matches('&').trim_start();
        if let Some(rest) = s.strip_prefix('\'') {
            // A lifetime: `'a `.
            s = rest.trim_start_matches(|c: char| c.is_alphanumeric() || c == '_').trim_start();
        }
        for word in ["mut ", "dyn ", "impl "] {
            s = s.strip_prefix(word).unwrap_or(s).trim_start();
        }
        if s == before {
            break;
        }
    }
    s.rsplit("::").next().unwrap_or(s).trim().to_string()
}

/// A definition capture, before it is nested into its scopes.
struct Definition {
    kind: NodeKind,
    name: String,
    name_bytes: Range<usize>,
    span: Span,
    signature: String,
    doc: Option<String>,
    /// The type it is declared on, when not nested inside it (see `Language::receiver`).
    receiver: Option<String>,
}

/// A reference capture, before it is attributed to the definition around it.
struct Reference {
    kind: EdgeKind,
    name: String,
    qualifier: Option<String>,
    /// The whole reference node.
    bytes: Range<usize>,
    name_bytes: Range<usize>,
    line: u32,
}

/// [`extract`] with `lang`'s tags query already compiled, for runs over many files.
pub fn extract_with_query(rel: &str, src: &[u8], lang: &dyn Language, query: &tree_sitter::Query) -> Result<FileIndex> {
    let file = file_record(rel, src, lang);
    let tree = parse(rel, src, lang)?;

    let (definitions, references) = captures(&tree, src, lang, query);
    let (nodes, ranges) = nest(rel, definitions.0, lang.scope_separator());
    let mut refs = attribute(rel, references, &definitions.1, &nodes, &ranges);
    refs.extend(lang.imports(tree.root_node(), src).iter().map(|import| import.to_raw_ref(rel)));
    refs.sort_by_key(|r| r.line);
    Ok(FileIndex { file: Some(file), nodes, refs })
}

/// The definitions, in source order (outer before inner), with the byte ranges of their names.
type Definitions = (Vec<(Range<usize>, Definition)>, HashSet<Range<usize>>);

/// Run `query` over `tree` and sort what it captures into definitions and references.
fn captures(tree: &tree_sitter::Tree, src: &[u8], lang: &dyn Language, query: &tree_sitter::Query) -> (Definitions, Vec<Reference>) {
    let names = query.capture_names();
    let text = |node: tree_sitter::Node<'_>| String::from_utf8_lossy(&src[node.byte_range()]).into_owned();
    let mut definitions = Vec::new();
    let mut name_ranges = HashSet::new();
    let mut seen = HashSet::new();
    let mut references = Vec::new();

    let mut cursor = tree_sitter::QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), src);
    while let Some(m) = matches.next() {
        let (mut tagged, mut name, mut qualifier) = (None, None, None);
        for c in m.captures {
            match names[c.index as usize] {
                "name" => name = Some(c.node),
                "qualifier" => qualifier = Some(c.node),
                tag if tag.starts_with("definition.") || tag.starts_with("reference.") => tagged = Some((tag, c.node)),
                _ => {}
            }
        }
        let (Some((tag, node)), Some(name)) = (tagged, name) else {
            continue;
        };
        if let Some(kind) = NodeKind::from_capture(tag) {
            if !seen.insert((node.byte_range(), kind)) {
                continue;
            }
            let full = text(name);
            name_ranges.insert(name.byte_range());
            let definition = Definition {
                kind,
                name: definition_name(&full),
                name_bytes: name.byte_range(),
                span: Span {
                    start_line: node.start_position().row as u32 + 1,
                    end_line: node.end_position().row as u32 + 1,
                    start_byte: node.start_byte() as u32,
                    end_byte: node.end_byte() as u32,
                },
                signature: lang.signature(node, src),
                doc: lang.doc(node, src),
                receiver: lang.receiver(node, src),
            };
            definitions.push((node.byte_range(), definition));
        } else if let Some(kind) = EdgeKind::from_capture(tag) {
            references.push(Reference {
                kind,
                name: text(name),
                qualifier: qualifier.map(text),
                bytes: node.byte_range(),
                name_bytes: name.byte_range(),
                line: name.start_position().row as u32 + 1,
            });
        }
    }
    definitions.sort_by_key(|(range, d)| (range.start, std::cmp::Reverse(range.end), d.name_bytes.start));
    // A catch-all pattern (`(type_identifier) @name @reference.type`) also matches the name
    // inside a qualified one (`util.Config`): that name is the qualified reference only, not a
    // bare `Config` as well, which would resolve to some local `Config`.
    let qualified: HashSet<(EdgeKind, usize, usize)> =
        references.iter().filter(|r| r.qualifier.is_some()).map(|r| (r.kind, r.name_bytes.start, r.name_bytes.end)).collect();
    references.retain(|r| r.qualifier.is_some() || !qualified.contains(&(r.kind, r.name_bytes.start, r.name_bytes.end)));
    ((definitions, name_ranges), references)
}

/// Turn definitions (sorted, outer before inner) into nodes named by the scopes around them.
/// Returns each node's byte range alongside.
fn nest(rel: &str, definitions: Vec<(Range<usize>, Definition)>, separator: &str) -> (Vec<Node>, Vec<Range<usize>>) {
    let mut nodes: Vec<Node> = Vec::with_capacity(definitions.len());
    let mut ranges: Vec<Range<usize>> = Vec::with_capacity(definitions.len());
    let mut stack: Vec<usize> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (range, d) in definitions {
        while let Some(&top) = stack.last() {
            let outer = &ranges[top];
            if outer.start <= range.start && range.end <= outer.end && *outer != range {
                break;
            }
            stack.pop();
        }
        let parent = stack.last().map(|&i| &nodes[i]);
        let qual_name = match (parent, &d.receiver) {
            (Some(p), _) => format!("{}{separator}{}", p.qual_name, d.name),
            (None, Some(receiver)) => format!("{receiver}{separator}{}", d.name),
            (None, None) => d.name.clone(),
        };
        let kind = match parent {
            Some(p) if d.kind == NodeKind::Function && p.kind.is_container() && p.kind != NodeKind::Module => NodeKind::Method,
            None if d.kind == NodeKind::Function && d.receiver.is_some() => NodeKind::Method,
            _ => d.kind,
        };
        let n = seen.entry(qual_name.clone()).or_insert(0);
        let id = node_id(rel, &qual_name, *n);
        *n += 1;
        stack.push(nodes.len());
        ranges.push(range);
        nodes.push(Node { id, kind, name: d.name, qual_name, file: rel.to_string(), span: d.span, signature: d.signature, doc: d.doc });
    }
    (nodes, ranges)
}

/// Give each reference to the innermost definition containing it, dropping those outside every
/// definition, definitions' own names, and exact duplicates.
fn attribute(
    rel: &str,
    mut references: Vec<Reference>,
    definition_names: &HashSet<Range<usize>>,
    nodes: &[Node],
    ranges: &[Range<usize>],
) -> Vec<RawRef> {
    references.sort_by_key(|r| (r.bytes.start, r.name_bytes.start));
    // The definitions that start at or before the current reference and may still hold it,
    // outermost first.
    let mut open: Vec<usize> = Vec::new();
    let mut next = 0;
    let mut seen = HashSet::new();
    let mut refs = Vec::new();
    for r in references {
        while next < ranges.len() && ranges[next].start <= r.bytes.start {
            while open.last().is_some_and(|&i| ranges[i].end <= ranges[next].start) {
                open.pop();
            }
            open.push(next);
            next += 1;
        }
        if definition_names.contains(&r.name_bytes) {
            continue;
        }
        let Some(&from) = open.iter().rev().find(|&&i| ranges[i].end >= r.bytes.end) else {
            continue;
        };
        let from = &nodes[from].id;
        if seen.insert((r.kind, from.clone(), r.name.clone(), r.qualifier.clone(), r.line)) {
            refs.push((
                r.name_bytes.start,
                RawRef { kind: r.kind, from: from.clone(), name: r.name, qualifier: r.qualifier, file: rel.to_string(), line: r.line },
            ));
        }
    }
    refs.sort_by_key(|&(at, _)| at);
    refs.into_iter().map(|(_, r)| r).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::rust::Rust;
    use crate::model::Import;

    const PARSER: &str = include_str!("../../tests/fixtures/rust/src/parser.rs");
    const LIB: &str = include_str!("../../tests/fixtures/rust/src/lib.rs");

    fn rust(rel: &str, src: &str) -> FileIndex {
        extract(rel, src.as_bytes(), &Rust).unwrap()
    }

    fn node<'a>(index: &'a FileIndex, id: &str) -> &'a Node {
        index.nodes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("no node {id}"))
    }

    fn has_ref(index: &FileIndex, kind: EdgeKind, from: &str, name: &str, qualifier: Option<&str>) -> bool {
        index.refs.iter().any(|r| r.kind == kind && r.from == from && r.name == name && r.qualifier.as_deref() == qualifier)
    }

    #[test]
    fn nodes_have_kinds_and_qualified_names() {
        let index = rust("src/parser.rs", PARSER);
        for (id, kind, qual_name) in [
            ("src/parser.rs::Parser", NodeKind::Struct, "Parser"),
            ("src/parser.rs::Token", NodeKind::Enum, "Token"),
            ("src/parser.rs::Parser#2", NodeKind::Impl, "Parser"),
            ("src/parser.rs::Parser::new", NodeKind::Method, "Parser::new"),
            ("src/parser.rs::Parser::parse", NodeKind::Method, "Parser::parse"),
            ("src/parser.rs::Parser::next_token", NodeKind::Method, "Parser::next_token"),
            ("src/parser.rs::Parser#3", NodeKind::Impl, "Parser"),
            ("src/parser.rs::Parser::greet", NodeKind::Method, "Parser::greet"),
        ] {
            let n = node(&index, id);
            assert_eq!((n.kind, n.qual_name.as_str()), (kind, qual_name), "{id}");
        }
        let new = node(&index, "src/parser.rs::Parser::new");
        assert_eq!(new.doc.as_deref(), Some("Make a parser over src."));
        assert_eq!(new.signature, "pub fn new(src: &str) -> Self");
        assert_eq!(node(&index, "src/parser.rs::Token").doc.as_deref(), Some("A token."));
    }

    #[test]
    fn ids_are_unique_and_nodes_are_in_source_order() {
        let index = rust("src/parser.rs", PARSER);
        let ids: HashSet<_> = index.nodes.iter().map(|n| &n.id).collect();
        assert_eq!(ids.len(), index.nodes.len());
        assert!(index.nodes.is_sorted_by_key(|n| n.span.start_byte));
        assert!(index.refs.is_sorted_by_key(|r| r.line));
    }

    #[test]
    fn lines_are_one_based() {
        let index = rust("a.rs", "fn a() {}\nfn b() {\n}\n");
        let lines: Vec<_> = index.nodes.iter().map(|n| (n.span.start_line, n.span.end_line)).collect();
        assert_eq!(lines, [(1, 1), (2, 3)]);
        assert_eq!(index.file.unwrap().lines, 3);
        assert_eq!(rust("a.rs", "fn a() {}").file.unwrap().lines, 1);
    }

    #[test]
    fn references_come_from_the_innermost_definition() {
        let index = rust("src/parser.rs", PARSER);
        let parse = "src/parser.rs::Parser::parse";
        assert!(has_ref(&index, EdgeKind::Calls, parse, "next_token", None));
        assert!(has_ref(&index, EdgeKind::Calls, parse, "helper", None));
        assert!(has_ref(&index, EdgeKind::Implements, "src/parser.rs::Parser#3", "Greeter", None));

        let lib = rust("src/lib.rs", LIB);
        assert_eq!(node(&lib, "src/lib.rs::Config::new").kind, NodeKind::Method);
        assert_eq!(node(&lib, "src/lib.rs::Config").doc.as_deref(), Some("The settings."));
        assert_eq!(node(&lib, "src/lib.rs::Greeter::greet").kind, NodeKind::Method);
        assert!(has_ref(&lib, EdgeKind::Calls, "src/lib.rs::run", "new", Some("parser::Parser")));
        assert!(has_ref(&lib, EdgeKind::Calls, "src/lib.rs::Config::new", "helper", Some("util")));
    }

    #[test]
    fn imports_are_raw_references_of_the_file() {
        let index = rust("src/parser.rs", include_str!("../../tests/fixtures/rust/src/parser.rs"));
        let imports: Vec<_> = index.refs.iter().filter_map(Import::from_raw_ref).collect();
        let import =
            |local: &str, module: &str, symbol: &str, line| Import { local: local.into(), module: module.into(), symbol: Some(symbol.into()), line };
        assert_eq!(imports, [import("Greeter", "crate", "Greeter", 1), import("helper", "crate::util", "helper", 2)]);
        assert!(index.refs.iter().filter(|r| r.kind == EdgeKind::Imports).all(|r| r.from == "src/parser.rs"));
    }

    #[test]
    fn a_definitions_own_name_is_not_a_reference() {
        let index = rust("a.rs", "struct A;\ntrait T {}\nimpl T for A {}\n");
        let refs: Vec<_> = index.refs.iter().map(|r| (r.kind, r.from.as_str(), r.name.as_str())).collect();
        assert_eq!(refs, [(EdgeKind::Implements, "a.rs::A#2", "T"), (EdgeKind::References, "a.rs::A#2", "T")]);
    }

    #[test]
    fn generics_are_cut_from_names_and_references_outside_definitions_dropped() {
        let index = rust("a.rs", "use x::Y;\nstatic_check!();\nimpl<T> Foo<T> { fn f() { g::<u8>(); h::i::<u8>(); } }\n");
        assert_eq!(node(&index, "a.rs::Foo::f").kind, NodeKind::Method);
        assert!(has_ref(&index, EdgeKind::Calls, "a.rs::Foo::f", "g", None));
        assert!(has_ref(&index, EdgeKind::Calls, "a.rs::Foo::f", "i", Some("h")));
        assert!(!index.refs.iter().any(|r| r.name == "static_check"));
    }

    #[test]
    fn a_bad_query_is_a_query_error() {
        struct Broken;
        impl Language for Broken {
            fn id(&self) -> &'static str {
                "broken"
            }
            fn extensions(&self) -> &'static [&'static str] {
                &["rs"]
            }
            fn grammar(&self) -> tree_sitter::Language {
                Rust.grammar()
            }
            fn tags_query(&self) -> &'static str {
                "(no_such_node) @name"
            }
        }
        assert!(matches!(extract("a.rs", b"", &Broken), Err(Error::Query { lang: "broken", .. })));
    }

    #[test]
    fn a_query_is_compiled_once_and_per_query_text() {
        /// Rust with another tags query.
        struct EditedRust;
        impl Language for EditedRust {
            fn id(&self) -> &'static str {
                "rust"
            }
            fn extensions(&self) -> &'static [&'static str] {
                &["rs"]
            }
            fn grammar(&self) -> tree_sitter::Language {
                Rust.grammar()
            }
            fn tags_query(&self) -> &'static str {
                "(function_item name: (identifier) @name) @definition.function"
            }
        }
        let rust = query_for(&Rust).unwrap();
        assert!(std::ptr::eq(rust, query_for(&Rust).unwrap()));
        assert!(!std::ptr::eq(rust, query_for(&EditedRust).unwrap()));
    }

    #[test]
    fn an_empty_file_is_only_a_record() {
        let index = rust("a.rs", "");
        assert_eq!(index.file.unwrap().lines, 0);
        assert!(index.nodes.is_empty() && index.refs.is_empty());
    }

    #[test]
    fn functions_in_an_inline_module_are_functions_not_methods() {
        let index = rust("src/a.rs", "mod tests {\n    fn check() {}\n}\nimpl S {\n    fn m(&self) {}\n}\n");
        assert_eq!(node(&index, "src/a.rs::tests::check").kind, NodeKind::Function);
        assert_eq!(node(&index, "src/a.rs::S::m").kind, NodeKind::Method);
    }

    #[test]
    fn the_record_carries_the_extractor_fingerprint() {
        let index = rust("src/a.rs", "fn f() {}\n");
        assert_eq!(index.file.unwrap().extractor, extractor_fingerprint(&crate::lang::rust::Rust));
    }

    #[test]
    fn a_type_standing_in_as_a_name_is_cut_to_the_type() {
        for (text, name) in [
            ("Foo", "Foo"),
            ("Foo<T>", "Foo"),
            ("&'a Foo", "Foo"),
            ("&'a mut Foo<'a, T>", "Foo"),
            ("&mut Foo", "Foo"),
            ("crate::x::Foo", "Foo"),
            ("std::vec::Vec<crate::Bar>", "Vec"),
            ("dyn Trait", "Trait"),
            ("Box<dyn Trait>", "Box"),
        ] {
            assert_eq!(definition_name(text), name, "{text}");
        }
    }

    #[test]
    fn impls_of_references_and_paths_qualify_methods_by_the_type_name() {
        let src =
            "impl<'a> IntoIterator for &'a Foo {\n    fn into_iter(self) {}\n}\nimpl fmt::Display for crate::x::Bar {\n    fn fmt(&self) {}\n}\n";
        let index = rust("src/a.rs", src);
        assert_eq!(node(&index, "src/a.rs::Foo::into_iter").kind, NodeKind::Method);
        assert_eq!(node(&index, "src/a.rs::Bar::fmt").kind, NodeKind::Method);
    }

    #[test]
    fn a_qualified_type_is_not_also_a_bare_one() {
        let src = "package server\n\ntype Config struct{}\n\nfunc New(c util.Config) {}\n";
        let index = extract("server.go", src.as_bytes(), &crate::lang::go::Go).unwrap();
        let config: Vec<_> = index.refs.iter().filter(|r| r.name == "Config").map(|r| r.qualifier.as_deref()).collect();
        assert_eq!(config, [Some("util")]);
    }

    #[test]
    fn a_go_const_in_a_function_body_is_not_a_symbol() {
        let src = "package main\n\nconst Max = 3\n\nconst (\n\tA = 1\n\tB = 2\n)\n\nfunc Run() {\n\tconst limit = 3\n}\n";
        let index = extract("main.go", src.as_bytes(), &crate::lang::go::Go).unwrap();
        let mut ids: Vec<_> = index.nodes.iter().map(|n| n.qual_name.as_str()).collect();
        ids.sort();
        assert_eq!(ids, ["A", "B", "Max", "Run"]);
    }
}
