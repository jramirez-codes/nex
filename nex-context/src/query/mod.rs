//! Pure functions over a [`Store`](crate::store::Store): what the tools ask the index. Every
//! query takes a [`Page`] (a row `limit`, a `max_tokens` budget and a `cursor`) and returns a
//! [`Paged`], so no response can grow without bound.
//!
//! ```text
//! query/
//!   mod.rs            Page, Paged, Budget, Ref, ChainStep, find_symbol, refs_into, freshness
//!   outline.rs        the repository's files and their top-level symbols
//!   summary.rs        one file's symbols: signatures and docs, no bodies
//!   symbol_source.rs  one symbol's source
//!   callers.rs        who calls a symbol
//!   usages.rs         every reference to a symbol
//!   call_chain.rs     what a symbol calls, transitively
//!   search.rs         symbols by name
//!   editing.rs        a symbol's neighbours: callers, callees and the types it uses
//!   test_support.rs   (tests) the Rust fixture repo, indexed, and helpers for hand-built indexes
//! ```

pub mod call_chain;
pub mod callers;
pub mod editing;
pub mod outline;
pub mod search;
pub mod summary;
pub mod symbol_source;
pub mod usages;

#[cfg(test)]
pub(crate) mod test_support;

use std::collections::HashMap;

use serde_json::Value;

use crate::model::{Edge, EdgeKind, Node, NodeKind};
use crate::query::symbol_source::SymbolSelector;
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// Where repository-relative `file` is on disk.
pub fn disk_path(store: &dyn Store, file: &str) -> std::path::PathBuf {
    file.split('/').fold(store.root().to_path_buf(), |p, part| p.join(part))
}

/// The contents of indexed file `file`, if they are still what was indexed. `Error::Stale` when
/// the file changed, is gone or unreadable, or isn't indexed but is on disk (created since; the
/// refresh then decides whether the index takes it); `NotFound` when
/// it is neither indexed nor on disk. Queries that read source or report spans call this, so
/// they never slice a file at offsets from an older version.
pub fn read_indexed(store: &dyn Store, file: &str) -> Result<Vec<u8>> {
    let path = disk_path(store, file);
    let stale = || Error::Stale { files: vec![file.to_string()] };
    let Some(record) = store.file(file)? else {
        return Err(if path.is_file() { stale() } else { Error::NotFound(format!("file {file} is not indexed")) });
    };
    // Gone, or unreadable now (permissions): stale either way, and refreshing drops it.
    let Ok(bytes) = std::fs::read(path) else {
        return Err(stale());
    };
    if bytes.len() as u64 != record.bytes || crate::index::extract::content_hash(&bytes) != record.hash {
        return Err(stale());
    }
    Ok(bytes)
}

/// Check that every one of `files` is still as indexed ([`read_indexed`]), for a query that
/// reports their spans: one `Error::Stale` naming all that aren't, so the dispatcher refreshes
/// them in one round.
pub fn check_fresh<'f>(store: &dyn Store, files: impl IntoIterator<Item = &'f str>) -> Result<()> {
    read_fresh(store, files).map(drop)
}

/// [`check_fresh`], keeping what it read: the contents of each of `files` (read once, however
/// often it is named), by path. Any error but `Stale` is returned at once.
pub fn read_fresh<'f>(store: &dyn Store, files: impl IntoIterator<Item = &'f str>) -> Result<HashMap<String, Vec<u8>>> {
    let mut seen = std::collections::HashSet::new();
    let mut contents = HashMap::new();
    let mut stale = Vec::new();
    for file in files {
        if !seen.insert(file) {
            continue;
        }
        match read_indexed(store, file) {
            Ok(bytes) => {
                contents.insert(file.to_string(), bytes);
            }
            Err(Error::Stale { files }) => stale.extend(files),
            Err(e) => return Err(e),
        }
    }
    if stale.is_empty() { Ok(contents) } else { Err(Error::Stale { files: stale }) }
}

/// How much a query may return, and where to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// At most this many items.
    pub limit: usize,
    /// At most about this many tokens of item text (see [`Budget`]).
    pub max_tokens: usize,
    /// Where the previous page stopped: a [`Paged::next_cursor`], or `None` for the first page.
    pub cursor: Option<String>,
}

impl Page {
    pub const DEFAULT_LIMIT: usize = 50;
    pub const MAX_LIMIT: usize = 500;
    pub const DEFAULT_MAX_TOKENS: usize = 4000;
    pub const MAX_MAX_TOKENS: usize = 32_000;

    /// `limit`, `max_tokens` and `cursor` from a tool call's arguments, with defaults for those
    /// missing and the maxima applied. Wrongly typed values are an `InvalidArgs` error.
    pub fn from_args(args: &Value) -> Result<Page> {
        let num = |key: &str, default: usize, max: usize| -> Result<usize> {
            match args.get(key) {
                None | Some(Value::Null) => Ok(default),
                Some(v) => match v.as_u64() {
                    Some(n) if n > 0 => Ok((n as usize).min(max)),
                    _ => Err(Error::InvalidArgs(format!("{key} must be a positive integer"))),
                },
            }
        };
        let cursor = match args.get("cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err(Error::InvalidArgs("cursor must be a string".into())),
        };
        Ok(Page {
            limit: num("limit", Self::DEFAULT_LIMIT, Self::MAX_LIMIT)?,
            max_tokens: num("max_tokens", Self::DEFAULT_MAX_TOKENS, Self::MAX_MAX_TOKENS)?,
            cursor,
        })
    }

    /// The item offset the cursor stands for (0 without one). Cursors are decimal offsets, but
    /// callers treat them as opaque.
    pub fn offset(&self) -> Result<usize> {
        match &self.cursor {
            None => Ok(0),
            Some(c) => c.parse().map_err(|_| Error::InvalidArgs(format!("bad cursor {c:?}"))),
        }
    }

    /// The cursor for a page starting at item `offset`.
    pub fn cursor_at(offset: usize) -> String {
        offset.to_string()
    }
}

impl Default for Page {
    fn default() -> Self {
        Page { limit: Self::DEFAULT_LIMIT, max_tokens: Self::DEFAULT_MAX_TOKENS, cursor: None }
    }
}

/// One page of a query's results.
#[derive(Debug, Clone, PartialEq)]
pub struct Paged<T> {
    pub items: Vec<T>,
    /// The cursor for the next page; `None` when this is the last.
    pub next_cursor: Option<String>,
    /// Items were dropped or cut short to fit the token budget.
    pub truncated: bool,
}

impl<T> Paged<T> {
    pub fn empty() -> Self {
        Paged { items: Vec::new(), next_cursor: None, truncated: false }
    }
}

/// A token budget being spent.
pub struct Budget<'a> {
    tokenizer: &'a dyn Tokenizer,
    left: usize,
}

impl<'a> Budget<'a> {
    pub fn new(tokenizer: &'a dyn Tokenizer, max_tokens: usize) -> Self {
        Budget { tokenizer, left: max_tokens }
    }

    /// Spend `text`'s tokens if they fit, and say whether they did. Nothing is spent when they
    /// don't.
    pub fn take(&mut self, text: &str) -> bool {
        let n = self.tokenizer.count(text);
        if n > self.left {
            return false;
        }
        self.left -= n;
        true
    }

    /// [`take`](Self::take) for a table row: its `cells`, every column the tool shows, joined
    /// with tabs as an NCX1 row is.
    pub fn take_row(&mut self, cells: &[&str]) -> bool {
        self.take(&cells.join("\t"))
    }

    pub fn left(&self) -> usize {
        self.left
    }
}

/// [`Budget::take_row`] for a row of the symbols table (`tools::tables::symbols_table`).
fn take_symbol_row(budget: &mut Budget, n: &Node) -> bool {
    let lines = format!("{}-{}", n.span.start_line, n.span.end_line);
    budget.take_row(&[&n.id, n.kind.as_str(), &n.qual_name, &n.file, &lines, &n.signature, n.doc.as_deref().unwrap_or("")])
}

/// At most this many edges into or out of one node are read; a node with more is a hub whose
/// full list would never fit a response anyway.
pub const MAX_EDGES: usize = 10_000;

/// A reference to a symbol, with the node it comes from (callers, usages).
#[derive(Debug, Clone, PartialEq)]
pub struct Ref {
    pub edge: Edge,
    /// The node the edge comes from: the symbol the reference sits in.
    pub node: Node,
    /// The 1-based line of the reference in `node.file` (see [`ref_line`]).
    pub line: u32,
}

/// One step of a call chain: an edge and the node it reaches.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainStep {
    /// 1 for the starting symbol's direct neighbours, 2 for theirs, ….
    pub depth: usize,
    pub edge: Edge,
    /// The node this step reaches: the callee when following calls, the caller when following
    /// callers.
    pub node: Node,
    /// `node` was already reached earlier in the chain (a cycle, or two paths to one symbol):
    /// the edge is listed, but the chain doesn't go on from `node` a second time.
    pub revisit: bool,
}

/// The one node `selector` names. By `id`: that node, or `NotFound`. By `name` (bare or
/// qualified, only in `file` if given): `NotFound` when nothing matches; when several do, `impl`
/// blocks are dropped in favour of the type they implement, and if more than one is still left
/// it is an `InvalidArgs` error listing (up to 10 of) their ids, so the caller can pass one.
pub fn find_symbol(store: &dyn Store, selector: &SymbolSelector) -> Result<Node> {
    if let Some(id) = &selector.id {
        return store.node(id)?.ok_or_else(|| Error::NotFound(format!("no symbol with id {id}")));
    }
    let Some(name) = &selector.name else {
        return Err(Error::InvalidArgs("give id or name".into()));
    };
    let mut nodes = store.nodes_named(name, selector.file.as_deref(), MAX_EDGES)?;
    if nodes.len() > 1 && nodes.iter().any(|n| n.kind != NodeKind::Impl) {
        nodes.retain(|n| n.kind != NodeKind::Impl);
    }
    match nodes.len() {
        0 => {
            let place = selector.file.as_ref().map(|f| format!(" in {f}")).unwrap_or_default();
            Err(Error::NotFound(format!("no symbol named {name}{place}")))
        }
        1 => Ok(nodes.remove(0)),
        n => {
            let ids: Vec<&str> = nodes.iter().take(10).map(|n| n.id.as_str()).collect();
            let more = if n > ids.len() { format!(" and {} more", n - ids.len()) } else { String::new() };
            Err(Error::InvalidArgs(format!("{name} is ambiguous, pass one of these as id: {}{more}", ids.join(", "))))
        }
    }
}

/// The line of the reference to `name` inside `from`: the first line of `from`'s span in `src`
/// (its file as indexed) where `name` appears as a whole word, else `from`'s first line. An edge
/// records only which symbols are joined, so this finds where. Comment lines are skipped, and so
/// is the first line when `name` is `from`'s own name (its declaration, not the reference).
pub fn ref_line(src: &[u8], from: &Node, name: &str) -> u32 {
    let body = src.get(from.span.start_byte as usize..from.span.end_byte as usize).unwrap_or_default();
    let body = String::from_utf8_lossy(body);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let is_comment = |line: &str| {
        let t = line.trim_start();
        ["//", "/*", "* ", "# ", "--"].iter().any(|c| t.starts_with(c)) || t == "*" || t == "#"
    };
    for (i, line) in body.lines().enumerate() {
        if is_comment(line) || (i == 0 && from.name == name) {
            continue;
        }
        let found = line.match_indices(name).any(|(at, _)| {
            let before = line[..at].chars().next_back();
            let after = line[at + name.len()..].chars().next();
            !before.is_some_and(is_word) && !after.is_some_and(is_word)
        });
        if found {
            return from.span.start_line + i as u32;
        }
    }
    from.span.start_line
}

/// The references into node `id` (only `kind` edges if given): each edge with the node it
/// comes from and the line it is on, sorted by confidence (highest first), then the from-node's
/// file, first line and id, and paged. Only the page's files are read (so only they can be
/// reported stale) and only its lines found, after sorting: the rows of one file are in the
/// order of the symbols they sit in. Each row costs the tokens of all its columns in the
/// references table ([`Budget::take_row`]); the first row is kept even when it alone is over
/// the budget. `NotFound` when `id` is not a node.
pub fn refs_into(store: &dyn Store, tokenizer: &dyn Tokenizer, id: &str, kind: Option<EdgeKind>, page: &Page) -> Result<Paged<Ref>> {
    let offset = page.offset()?;
    let target = store.node(id)?.ok_or_else(|| Error::NotFound(format!("no symbol with id {id}")))?;
    let mut edges = store.edges_to(id, kind, MAX_EDGES + 1)?;
    // More than can be listed: say so rather than end the pages as if complete.
    let capped = edges.len() > MAX_EDGES;
    edges.truncate(MAX_EDGES);
    let mut froms = Vec::new();
    for edge in edges {
        if let Some(node) = store.node(&edge.from)? {
            froms.push((edge, node));
        }
    }
    froms.sort_by(|(ae, a), (be, b)| {
        be.confidence
            .total_cmp(&ae.confidence)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.span.start_line.cmp(&b.span.start_line))
            .then_with(|| a.id.cmp(&b.id))
    });
    let total = froms.len();
    let rows: Vec<(Edge, Node)> = froms.into_iter().skip(offset).take(page.limit).collect();
    // Every file on the page changed since indexing is reported at once, so one refresh does.
    let sources = read_fresh(store, rows.iter().map(|(_, n)| n.file.as_str()))?;
    let mut budget = Budget::new(tokenizer, page.max_tokens);
    let mut items = Vec::new();
    let mut truncated = false;
    for (edge, node) in rows {
        let line = ref_line(&sources[&node.file], &node, &target.name);
        let fits =
            budget.take_row(&[&node.file, &line.to_string(), edge.kind.as_str(), &format!("{:.2}", edge.confidence), &node.id, &node.signature]);
        let r = Ref { edge, node, line };
        if !fits {
            truncated = true;
            if items.is_empty() {
                items.push(r);
            }
            break;
        }
        items.push(r);
    }
    let end = offset.saturating_add(items.len());
    let next_cursor = (end < total).then(|| Page::cursor_at(end));
    Ok(Paged { items, next_cursor, truncated: truncated || capped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::savings::Tokenizer;
    use crate::savings::tokenizer::CharsDiv4;
    use serde_json::json;

    #[test]
    fn page_from_args() {
        assert_eq!(Page::from_args(&json!({})).unwrap(), Page::default());
        let p = Page::from_args(&json!({"limit": 5, "max_tokens": 100, "cursor": "10"})).unwrap();
        assert_eq!((p.limit, p.max_tokens, p.offset().unwrap()), (5, 100, 10));
        assert_eq!(Page::from_args(&json!({"limit": 100_000})).unwrap().limit, Page::MAX_LIMIT);
        assert!(Page::from_args(&json!({"limit": 0})).is_err());
        assert!(Page::from_args(&json!({"limit": "5"})).is_err());
        assert!(Page::from_args(&json!({"cursor": 3})).is_err());
        let bad = Page { cursor: Some("x".into()), ..Page::default() };
        assert!(bad.offset().is_err());
    }

    #[test]
    fn find_symbol_picks_one_or_explains() {
        let (_dir, store) = test_support::fixture();
        let by_name = |name: &str, file: Option<&str>| SymbolSelector { id: None, name: Some(name.into()), file: file.map(str::to_string) };
        assert_eq!(find_symbol(&store, &by_name("helper", None)).unwrap().id, "src/util.rs::helper");
        // The struct, not its `impl` blocks.
        assert_eq!(find_symbol(&store, &by_name("Parser", None)).unwrap().id, "src/parser.rs::Parser");
        assert_eq!(find_symbol(&store, &by_name("new", Some("src/lib.rs"))).unwrap().id, "src/lib.rs::Config::new");
        let Err(Error::InvalidArgs(msg)) = find_symbol(&store, &by_name("new", None)) else { panic!() };
        assert!(msg.contains("src/lib.rs::Config::new") && msg.contains("src/parser.rs::Parser::new"), "{msg}");
        assert!(matches!(find_symbol(&store, &by_name("nope", None)), Err(Error::NotFound(_))));
        let id = SymbolSelector { id: Some("src/util.rs::nope".into()), ..SymbolSelector::default() };
        assert!(matches!(find_symbol(&store, &id), Err(Error::NotFound(_))));
        assert!(matches!(find_symbol(&store, &SymbolSelector::default()), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn refs_into_finds_the_lines_and_sorts() {
        let (_dir, store) = test_support::fixture();
        let all = refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &Page::default()).unwrap();
        let got: Vec<_> = all.items.iter().map(|r| (r.node.id.as_str(), r.line)).collect();
        // Config::new calls it on line 14, Parser::parse on line 22 (with less confidence).
        assert_eq!(got, [("src/lib.rs::Config::new", 14), ("src/parser.rs::Parser::parse", 22)]);
        assert!(all.items[0].edge.confidence >= all.items[1].edge.confidence);
        let first = refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &Page { limit: 1, ..Page::default() }).unwrap();
        assert_eq!((first.items.len(), first.next_cursor.as_deref()), (1, Some("1")));
        let tiny = refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &Page { max_tokens: 1, ..Page::default() }).unwrap();
        assert_eq!((tiny.items.len(), tiny.truncated, tiny.next_cursor.as_deref()), (1, true, Some("1")));
        let calls = refs_into(&store, &CharsDiv4, "src/parser.rs::Token", Some(EdgeKind::Calls), &Page::default()).unwrap();
        assert!(calls.items.is_empty());
        assert!(matches!(refs_into(&store, &CharsDiv4, "nope", None, &Page::default()), Err(Error::NotFound(_))));
    }

    #[test]
    fn ref_line_wants_a_whole_word() {
        let src = "fn f() {\n    helpers();\n    helper();\n}\n";
        let node = Node {
            id: "a.rs::f".into(),
            kind: NodeKind::Function,
            name: "f".into(),
            qual_name: "f".into(),
            file: "a.rs".into(),
            span: crate::model::Span { start_line: 5, end_line: 8, start_byte: 0, end_byte: src.len() as u32 },
            signature: "fn f()".into(),
            doc: None,
        };
        assert_eq!(ref_line(src.as_bytes(), &node, "helper"), 7);
        assert_eq!(ref_line(src.as_bytes(), &node, "absent"), 5);
    }

    #[test]
    fn ref_line_skips_comments_and_the_declaration() {
        let src = "fn parse() {\n    // parse the input\n    inner.parse();\n}\n";
        let node = Node {
            id: "a.rs::parse".into(),
            kind: NodeKind::Function,
            name: "parse".into(),
            qual_name: "parse".into(),
            file: "a.rs".into(),
            span: crate::model::Span { start_line: 1, end_line: 4, start_byte: 0, end_byte: src.len() as u32 },
            signature: "fn parse()".into(),
            doc: None,
        };
        assert_eq!(ref_line(src.as_bytes(), &node, "parse"), 3);
    }

    #[test]
    fn refs_into_reports_every_stale_file_at_once() {
        let (dir, store) = test_support::fixture();
        for f in ["src/lib.rs", "src/parser.rs"] {
            let path = dir.path().join(f);
            std::fs::write(&path, format!("// edited\n{}", std::fs::read_to_string(&path).unwrap())).unwrap();
        }
        match refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &Page::default()) {
            Err(Error::Stale { mut files }) => {
                files.sort();
                assert_eq!(files, ["src/lib.rs", "src/parser.rs"]);
            }
            other => panic!("{:?}", other.map(|p| p.items.len())),
        }
    }

    #[test]
    fn refs_into_says_when_there_are_more_than_it_lists() {
        let (_dir, mut store) = test_support::fixture();
        let edges: Vec<Edge> = (0..=MAX_EDGES)
            .map(|i| Edge { kind: EdgeKind::Calls, from: format!("gone{i}"), to: "src/util.rs::helper".into(), confidence: 1.0 })
            .chain(std::iter::once(Edge {
                kind: EdgeKind::Calls,
                from: "src/lib.rs::Config::new".into(),
                to: "src/util.rs::helper".into(),
                confidence: 0.5,
            }))
            .collect();
        store.replace_edges(&edges).unwrap();
        let page = refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &Page::default()).unwrap();
        assert!(page.truncated, "the edges past MAX_EDGES are not silently dropped");
    }

    #[test]
    fn refs_into_reads_only_the_page() {
        let (dir, store) = test_support::fixture();
        let path = dir.path().join("src/parser.rs");
        std::fs::write(&path, format!("// edited\n{}", std::fs::read_to_string(&path).unwrap())).unwrap();
        let run = |cursor: Option<&str>| {
            let page = Page { limit: 1, cursor: cursor.map(str::to_string), ..Page::default() };
            refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &page)
        };
        let first = run(None).unwrap();
        assert_eq!(first.items[0].node.file, "src/lib.rs");
        match run(first.next_cursor.as_deref()) {
            Err(Error::Stale { files }) => assert_eq!(files, ["src/parser.rs"]),
            other => panic!("{:?}", other.map(|p| p.items.len())),
        }
    }

    #[test]
    fn refs_into_charges_every_column() {
        let (_dir, store) = test_support::fixture();
        let run = |max_tokens| refs_into(&store, &CharsDiv4, "src/util.rs::helper", None, &Page { max_tokens, ..Page::default() }).unwrap();
        let all = run(Page::DEFAULT_MAX_TOKENS);
        // Room for both rows if only their place and signature were charged.
        let partial = all.items.iter().map(|r| CharsDiv4.count(&format!("{}:{} {}", r.node.file, r.line, r.node.signature))).sum();
        let cut = run(partial);
        assert_eq!((cut.items.len(), cut.truncated), (1, true));
    }

    #[test]
    fn budget_take_row_charges_every_cell() {
        let cells = ["1234", "5678", "", "9"];
        let cost = CharsDiv4.count("1234\t5678\t\t9");
        let mut short = Budget::new(&CharsDiv4, cost - 1);
        assert!(!short.take_row(&cells));
        assert_eq!(short.left(), cost - 1);
        let mut exact = Budget::new(&CharsDiv4, cost);
        assert!(exact.take_row(&cells));
        assert_eq!(exact.left(), 0);
    }

    #[test]
    fn budget_spends_only_what_fits() {
        let mut b = Budget::new(&CharsDiv4, 3);
        assert!(b.take("12345678"));
        assert!(!b.take("12345678"));
        assert_eq!(b.left(), 1);
        assert!(b.take("1234"));
        assert_eq!(b.left(), 0);
    }
}
