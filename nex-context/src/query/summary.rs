//! A file's summary: its symbols' signatures and docs, no bodies.

use crate::Result;
use crate::model::Node;
use crate::query::{Budget, Page, Paged, read_indexed};
use crate::savings::Tokenizer;
use crate::store::Store;

/// The symbols of `file` (repository-relative), in source order. `NotFound` when the file is
/// not in the index.
pub fn summary(store: &dyn Store, tokenizer: &dyn Tokenizer, file: &str, page: &Page) -> Result<Paged<Node>> {
    let offset = page.offset()?;
    // Spans and signatures are only as good as the file is unchanged.
    read_indexed(store, file)?;
    let nodes = store.nodes_in_file(file)?;
    let total = nodes.len();
    let mut budget = Budget::new(tokenizer, page.max_tokens);
    let mut items = Vec::new();
    let mut truncated = false;
    for mut node in nodes.into_iter().skip(offset).take(page.limit) {
        let text = format!("{}\n{}", node.signature, node.doc.as_deref().unwrap_or(""));
        if !budget.take(&text) {
            truncated = true;
            if items.is_empty() {
                node.doc = None;
                items.push(node);
            }
            break;
        }
        items.push(node);
    }
    let end = offset.saturating_add(items.len());
    let next_cursor = (end < total).then(|| Page::cursor_at(end));
    Ok(Paged { items, next_cursor, truncated })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::model::{FileIndex, FileRecord, NodeKind, Span, node_id};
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

    fn run(store: &SnapshotStore, file: &str, page: Page) -> Result<Paged<Node>> {
        summary(store, &CharsDiv4, file, &page)
    }

    fn names(page: &Paged<Node>) -> Vec<&str> {
        page.items.iter().map(|n| n.qual_name.as_str()).collect()
    }

    #[test]
    fn an_unknown_file_is_not_found() {
        let (_dir, store) = fixture();
        assert!(matches!(run(&store, "src/none.rs", Page::default()), Err(Error::NotFound(_))));
    }

    #[test]
    fn lists_symbols_in_source_order() {
        let (_dir, store) = fixture();
        let all = run(&store, "src/a.rs", Page::default()).unwrap();
        assert_eq!(names(&all), ["Thing", "Thing", "Thing::new", "free"]);
        assert_eq!(all.items[2].signature, "pub fn new() -> Self");
        assert_eq!(all.items[2].doc.as_deref(), Some("Make one."));
        assert_eq!(all.items[3].doc, None);
        assert_eq!((all.next_cursor.as_deref(), all.truncated), (None, false));
    }

    #[test]
    fn pages_by_limit_and_cursor() {
        let (_dir, store) = fixture();
        let first = run(&store, "src/a.rs", Page { limit: 3, ..Page::default() }).unwrap();
        assert_eq!(names(&first), ["Thing", "Thing", "Thing::new"]);
        assert_eq!((first.next_cursor.as_deref(), first.truncated), (Some("3"), false));
        let rest = run(&store, "src/a.rs", Page { limit: 3, cursor: first.next_cursor, ..Page::default() }).unwrap();
        assert_eq!(names(&rest), ["free"]);
        assert_eq!(rest.next_cursor, None);
        let past = Page { cursor: Some(usize::MAX.to_string()), ..Page::default() };
        let past = run(&store, "src/a.rs", past).unwrap();
        assert!(past.items.is_empty() && past.next_cursor.is_none());
    }

    #[test]
    fn a_tiny_budget_gives_one_symbol_without_its_doc() {
        let (_dir, store) = fixture();
        let tiny = run(&store, "src/a.rs", Page { max_tokens: 1, ..Page::default() }).unwrap();
        assert_eq!(names(&tiny), ["Thing"]);
        assert_eq!(tiny.items[0].doc, None);
        assert_eq!((tiny.next_cursor.as_deref(), tiny.truncated), (Some("1"), true));
    }
}
