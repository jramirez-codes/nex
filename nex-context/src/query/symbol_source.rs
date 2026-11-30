//! A symbol's source code, read from the file on disk at the indexed span.

use std::collections::HashMap;

use crate::model::{Node, Span};
use crate::query::{Budget, Page, Paged, read_indexed};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// Which symbol(s) to fetch: by `id`, or by `name` (a bare or qualified name), optionally only
/// in `file`. At least one of `id` and `name` is set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SymbolSelector {
    pub id: Option<String>,
    pub name: Option<String>,
    pub file: Option<String>,
}

/// At most this many symbols of one name are considered.
const MAX_CANDIDATES: usize = 1000;

/// A symbol and its source.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolSource {
    pub node: Node,
    pub source: String,
    /// `source` was cut short to fit the token budget.
    pub truncated: bool,
}

/// The source of every symbol `selector` matches.
pub fn symbol_source(store: &dyn Store, tokenizer: &dyn Tokenizer, selector: &SymbolSelector, page: &Page) -> Result<Paged<SymbolSource>> {
    let offset = page.offset()?;
    let candidates = candidates(store, selector)?;
    let total = candidates.len();
    let page_nodes: Vec<Node> = candidates.into_iter().skip(offset).take(page.limit).collect();

    // Every file on the page, read once; all the stale ones reported together, so one refresh
    // brings them all up to date.
    let mut contents: HashMap<&str, Vec<u8>> = HashMap::new();
    let mut stale = Vec::new();
    for node in &page_nodes {
        if contents.contains_key(node.file.as_str()) || stale.contains(&node.file) {
            continue;
        }
        match read_indexed(store, &node.file) {
            Ok(bytes) => {
                contents.insert(&node.file, bytes);
            }
            Err(Error::Stale { files }) => stale.extend(files),
            Err(e) => return Err(e),
        }
    }
    if !stale.is_empty() {
        return Err(Error::Stale { files: stale });
    }

    let mut budget = Budget::new(tokenizer, page.max_tokens);
    let mut items = Vec::new();
    let mut truncated = false;
    for node in page_nodes.iter().cloned() {
        let source = slice(&contents[node.file.as_str()], &node.span);
        if !budget.take(&source) {
            truncated = true;
            if items.is_empty() {
                let source = cut(tokenizer, &source, budget.left());
                items.push(SymbolSource { node, source, truncated: true });
            }
            break;
        }
        items.push(SymbolSource { node, source, truncated: false });
    }
    let end = offset.saturating_add(items.len());
    let next_cursor = (end < total).then(|| Page::cursor_at(end));
    Ok(Paged { items, next_cursor, truncated })
}

/// The nodes `selector` matches; never empty.
fn candidates(store: &dyn Store, selector: &SymbolSelector) -> Result<Vec<Node>> {
    if let Some(id) = &selector.id {
        let node = store.node(id)?.ok_or_else(|| Error::NotFound(format!("no symbol with id {id}")))?;
        return Ok(vec![node]);
    }
    let Some(name) = &selector.name else {
        return Err(Error::InvalidArgs("give id or name".into()));
    };
    let nodes = store.nodes_named(name, selector.file.as_deref(), MAX_CANDIDATES)?;
    if nodes.is_empty() {
        // A file asked for by name that isn't indexed but is on disk was created since.
        if let Some(file) = &selector.file
            && store.file(file)?.is_none()
            && crate::query::disk_path(store, file).is_file()
        {
            return Err(Error::Stale { files: vec![file.clone()] });
        }
        let place = selector.file.as_ref().map(|f| format!(" in {f}")).unwrap_or_default();
        return Err(Error::NotFound(format!("no symbol named {name}{place}")));
    }
    Ok(nodes)
}

/// `span`'s bytes of `src` (the file as indexed, see `read_indexed`), as text. The bytes are cut
/// before decoding, so an invalid byte earlier in the file can't shift the span.
fn slice(src: &[u8], span: &Span) -> String {
    let bytes = src.get(span.start_byte as usize..span.end_byte as usize).unwrap_or_default();
    String::from_utf8_lossy(bytes).into_owned()
}

/// As many whole lines of `source` as fit in `left` tokens (less 10 for the note), then a note
/// of how many were left out.
fn cut(tokenizer: &dyn Tokenizer, source: &str, left: usize) -> String {
    let room = left.saturating_sub(10);
    let lines: Vec<&str> = source.lines().collect();
    let mut kept = String::new();
    let mut count = 0;
    for line in &lines {
        let end = kept.len();
        if count > 0 {
            kept.push('\n');
        }
        kept.push_str(line);
        if tokenizer.count(&kept) > room {
            kept.truncate(end);
            break;
        }
        count += 1;
    }
    format!("{kept}\n… ({} more lines)", lines.len() - count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::model::{FileIndex, FileRecord, NodeKind, node_id};
    use crate::savings::tokenizer::CharsDiv4;
    use crate::store::SnapshotStore;

    const A: &str = "/// A thing.
pub struct Thing { n: u32 }
impl Thing {
    /// Make one.
    pub fn new() -> Self { Thing { n: 1 } }
}
pub fn free() -> u32 { 2 }
";
    const B: &str = "pub fn other() {}\n";

    /// The node whose text runs from `start` through the next `end` after it.
    #[allow(clippy::too_many_arguments)]
    fn node(file: &str, src: &str, kind: NodeKind, qual: &str, n: usize, start: &str, end: &str, doc: Option<&str>) -> Node {
        let from = src.find(start).unwrap();
        let to = from + src[from..].find(end).unwrap() + end.len();
        let line = |at: usize| src[..at].matches('\n').count() as u32 + 1;
        Node {
            id: node_id(file, qual, n),
            kind,
            name: qual.rsplit("::").next().unwrap().to_string(),
            qual_name: qual.to_string(),
            file: file.to_string(),
            span: Span { start_line: line(from), end_line: line(to - 1), start_byte: from as u32, end_byte: to as u32 },
            signature: start.to_string(),
            doc: doc.map(str::to_string),
        }
    }

    fn index(path: &str, src: &str, nodes: Vec<Node>) -> FileIndex {
        let record = FileRecord {
            path: path.into(),
            lang: "rust".into(),
            hash: crate::index::extract::content_hash(src.as_bytes()),
            extractor: String::new(),
            bytes: src.len() as u64,
            lines: src.lines().count() as u32,
            tokens: 0,
        };
        FileIndex { file: Some(record), nodes, refs: vec![] }
    }

    fn fixture() -> (tempfile::TempDir, SnapshotStore) {
        let dir = tempfile::tempdir().unwrap();
        for (path, src) in [("src/a.rs", A), ("lib/b.rs", B)] {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, src).unwrap();
        }
        let a = vec![
            node("src/a.rs", A, NodeKind::Struct, "Thing", 0, "pub struct Thing", "u32 }", Some("A thing.")),
            node("src/a.rs", A, NodeKind::Impl, "Thing", 1, "impl Thing", "\n}", None),
            node("src/a.rs", A, NodeKind::Method, "Thing::new", 0, "pub fn new() -> Self", "} }", Some("Make one.")),
            node("src/a.rs", A, NodeKind::Function, "free", 0, "pub fn free() -> u32", "}", None),
        ];
        let b = vec![node("lib/b.rs", B, NodeKind::Function, "other", 0, "pub fn other()", "{}", None)];
        let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
        store.apply(&[index("src/a.rs", A, a), index("lib/b.rs", B, b)], &[]).unwrap();
        (dir, store)
    }

    const NEW: &str = "pub fn new() -> Self { Thing { n: 1 } }";

    fn by_name(name: &str, file: Option<&str>) -> SymbolSelector {
        SymbolSelector { id: None, name: Some(name.into()), file: file.map(str::to_string) }
    }

    fn by_id(id: &str) -> SymbolSelector {
        SymbolSelector { id: Some(id.into()), ..SymbolSelector::default() }
    }

    fn run(store: &SnapshotStore, selector: &SymbolSelector, page: Page) -> Result<Paged<SymbolSource>> {
        symbol_source(store, &CharsDiv4, selector, &page)
    }

    #[test]
    fn finds_by_id_and_by_either_name() {
        let (_dir, store) = fixture();
        for selector in [by_id("src/a.rs::Thing::new"), by_name("new", None), by_name("Thing::new", Some("src/a.rs"))] {
            let found = run(&store, &selector, Page::default()).unwrap();
            assert_eq!(found.items.len(), 1, "{selector:?}");
            assert_eq!(found.items[0].source, NEW);
            assert!(!found.items[0].truncated && !found.truncated);
            assert_eq!(found.next_cursor, None);
        }
    }

    #[test]
    fn pages_over_the_matches() {
        let (_dir, store) = fixture();
        let first = run(&store, &by_name("Thing", None), Page { limit: 1, ..Page::default() }).unwrap();
        assert_eq!(first.items[0].source, "pub struct Thing { n: u32 }");
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        let second = run(&store, &by_name("Thing", None), Page { cursor: first.next_cursor, ..Page::default() }).unwrap();
        assert!(second.items[0].source.starts_with("impl Thing {"));
        assert_eq!(second.next_cursor, None);
        // A later match that doesn't fit is left for the next page, not cut.
        let max_tokens = CharsDiv4.count("pub struct Thing { n: u32 }");
        let cut = run(&store, &by_name("Thing", None), Page { max_tokens, ..Page::default() }).unwrap();
        assert_eq!(cut.items.len(), 1);
        assert!(!cut.items[0].truncated && cut.truncated);
        assert_eq!(cut.next_cursor.as_deref(), Some("1"));
    }

    #[test]
    fn reports_what_it_cannot_find() {
        let (_dir, store) = fixture();
        let not_found = |s: SymbolSelector| match run(&store, &s, Page::default()) {
            Err(Error::NotFound(msg)) => msg,
            other => panic!("{other:?}"),
        };
        assert_eq!(not_found(by_name("new", Some("lib/b.rs"))), "no symbol named new in lib/b.rs");
        assert_eq!(not_found(by_name("nope", None)), "no symbol named nope");
        assert_eq!(not_found(by_id("nope")), "no symbol with id nope");
        assert!(matches!(run(&store, &SymbolSelector::default(), Page::default()), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn cuts_a_long_symbol_to_whole_lines() {
        let (dir, mut store) = fixture();
        let body: String = (0..100).map(|i| format!("    let value_{i} = {i};\n")).collect();
        let src = format!("fn long() {{\n{body}}}\n");
        std::fs::write(dir.path().join("src/long.rs"), &src).unwrap();
        let long = node("src/long.rs", &src, NodeKind::Function, "long", 0, "fn long()", "\n}", None);
        store.apply(&[index("src/long.rs", &src, vec![long])], &[]).unwrap();
        let found = run(&store, &by_name("long", None), Page { max_tokens: 50, ..Page::default() }).unwrap();
        let item = &found.items[0];
        assert!(item.truncated && found.truncated);
        assert!(item.source.ends_with("more lines)"), "{}", item.source);
        let (kept, note) = item.source.rsplit_once("\n… (").unwrap();
        assert!(CharsDiv4.count(kept) <= 40);
        assert!(src.starts_with(&format!("{kept}\n")));
        assert_eq!(note, format!("{} more lines)", 102 - kept.lines().count()));
    }

    #[test]
    fn a_file_changed_since_indexing_is_stale_not_sliced() {
        let (dir, store) = fixture();
        let a = dir.path().join("src/a.rs");
        let stale = |store: &SnapshotStore| matches!(run(store, &by_name("new", None), Page::default()), Err(Error::Stale { files }) if files == ["src/a.rs"]);
        // One line added above: the old offsets would cut the wrong text.
        std::fs::write(&a, format!("// moved everything down\n{A}")).unwrap();
        assert!(stale(&store));
        // Same length, different bytes.
        std::fs::write(&a, A.replace("Thing", "Thong")).unwrap();
        assert!(stale(&store));
        std::fs::remove_file(&a).unwrap();
        assert!(stale(&store));
    }

    #[test]
    fn invalid_utf8_before_a_symbol_does_not_shift_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut src = b"// caf\xe9\n".to_vec();
        let at = src.len();
        src.extend_from_slice(b"fn after() {}\n");
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        std::fs::write(dir.path().join("src/c.rs"), &src).unwrap();
        let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
        let node = Node {
            id: node_id("src/c.rs", "after", 0),
            kind: NodeKind::Function,
            name: "after".into(),
            qual_name: "after".into(),
            file: "src/c.rs".into(),
            span: Span { start_line: 2, end_line: 2, start_byte: at as u32, end_byte: (src.len() - 1) as u32 },
            signature: "fn after()".into(),
            doc: None,
        };
        let record = FileRecord {
            path: "src/c.rs".into(),
            lang: "rust".into(),
            hash: crate::index::extract::content_hash(&src),
            extractor: String::new(),
            bytes: src.len() as u64,
            lines: 2,
            tokens: 0,
        };
        store.apply(&[FileIndex { file: Some(record), nodes: vec![node], refs: vec![] }], &[]).unwrap();
        let found = run(&store, &by_name("after", None), Page::default()).unwrap();
        assert_eq!(found.items[0].source, "fn after() {}");
    }
}
