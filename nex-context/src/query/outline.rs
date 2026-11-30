//! The repository outline: its files, each with its symbol count and top-level symbols.
//!
//! The index changes between pages as files are reindexed, so the cursor here is not a bare
//! offset but `"{offset}:{last_path}"`: the offset of the next file and the path of the last one
//! returned. When the file before `offset` is no longer `last_path`, the next page starts after
//! `last_path` in path order, so files added or removed before it are neither skipped over nor
//! repeated.

use crate::model::{FileRecord, Node};
use crate::query::{Budget, Page, Paged, read_indexed};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// How many files are read at a time when finding a cursor's place in a changed index.
const SCAN_CHUNK: usize = 1000;

/// One file in the outline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    pub file: FileRecord,
    /// Every symbol in the file.
    pub symbols: usize,
    /// Qualified names of the symbols not nested in another, in source order.
    pub top_level: Vec<String>,
}

/// Files whose path starts with `prefix` (all when `None`), sorted by path. The page's cursor
/// is `"{offset}:{last_path}"` (see the module docs), not [`Page::offset`]'s decimal one;
/// `InvalidArgs` when it is malformed or its path is outside `prefix`.
pub fn outline(store: &dyn Store, tokenizer: &dyn Tokenizer, prefix: Option<&str>, page: &Page) -> Result<Paged<OutlineEntry>> {
    let offset = resume(store, prefix, page.cursor.as_deref())?;
    // One more than the page holds, to learn whether anything is left.
    let files = store.files(prefix, offset, page.limit.saturating_add(1))?;
    let total = files.len();
    // Files changed, gone or unreadable since they were indexed: reported, so the dispatcher
    // updates or drops them and the outline only lists files as they are.
    let mut stale = Vec::new();
    for f in files.iter().take(page.limit) {
        match read_indexed(store, &f.path) {
            Ok(_) => {}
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
    for file in files.into_iter().take(page.limit) {
        let nodes = store.nodes_in_file(&file.path)?;
        let mut entry = OutlineEntry { file, symbols: nodes.len(), top_level: top_level(nodes) };
        let text = format!("{} {} {} {} {}", entry.file.path, entry.file.lang, entry.file.lines, entry.symbols, entry.top_level.join(", "));
        if !budget.take(&text) {
            truncated = true;
            if items.is_empty() {
                entry.top_level.clear();
                items.push(entry);
            }
            break;
        }
        items.push(entry);
    }
    let next_cursor = items.last().filter(|_| total > items.len()).map(|last| encode(offset.saturating_add(items.len()), &last.file.path));
    Ok(Paged { items, next_cursor, truncated })
}

/// The cursor for the page after the one ending with file `last`, the next file being at
/// `offset`.
fn encode(offset: usize, last: &str) -> String {
    format!("{offset}:{last}")
}

/// A cursor's offset and last path. It splits at the first `':'`, so the path may hold more.
fn decode(cursor: &str) -> Result<(usize, String)> {
    cursor
        .split_once(':')
        .and_then(|(offset, last)| Some((offset.parse().ok()?, last.to_string())))
        .ok_or_else(|| Error::InvalidArgs(format!("bad cursor {cursor:?}")))
}

/// The offset (among the files under `prefix`) to read the page at `cursor` from: the cursor's
/// own while the file before it is still its last path, else the number of files now sorting
/// at or before that path.
fn resume(store: &dyn Store, prefix: Option<&str>, cursor: Option<&str>) -> Result<usize> {
    let Some(cursor) = cursor else { return Ok(0) };
    let (offset, last) = decode(cursor)?;
    if prefix.is_some_and(|p| !last.starts_with(p)) {
        return Err(Error::InvalidArgs("cursor is from another prefix".into()));
    }
    if offset >= 1 && store.files(prefix, offset - 1, 1)?.first().is_some_and(|f| f.path == last) {
        return Ok(offset);
    }
    let mut before = 0;
    loop {
        let files = store.files(prefix, before, SCAN_CHUNK)?;
        let n = files.iter().take_while(|f| f.path <= last).count();
        before += n;
        // Fewer than a chunk: a later path, or the end of the files, was reached.
        if n < SCAN_CHUNK {
            return Ok(before);
        }
    }
}

/// The qualified names of the nodes (in source order) not nested in another.
fn top_level(nodes: Vec<Node>) -> Vec<String> {
    let mut outer_end = 0;
    let mut names = Vec::new();
    for node in nodes {
        if node.span.start_byte >= outer_end {
            outer_end = node.span.end_byte;
            names.push(node.qual_name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::model::{FileIndex, NodeKind, Span, node_id};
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

    fn run(store: &SnapshotStore, prefix: Option<&str>, page: Page) -> Result<Paged<OutlineEntry>> {
        outline(store, &CharsDiv4, prefix, &page)
    }

    fn paths(page: &Paged<OutlineEntry>) -> Vec<&str> {
        page.items.iter().map(|e| e.file.path.as_str()).collect()
    }

    #[test]
    fn lists_files_sorted_with_their_top_level_symbols() {
        let (_dir, store) = fixture();
        let all = run(&store, None, Page::default()).unwrap();
        assert_eq!(paths(&all), ["lib/b.rs", "src/a.rs"]);
        assert_eq!((all.next_cursor.as_deref(), all.truncated), (None, false));
        let a = &all.items[1];
        assert_eq!(a.symbols, 4);
        assert_eq!(a.top_level, ["Thing", "Thing", "free"]);
        assert!(!a.top_level.contains(&"Thing::new".to_string()));
        assert_eq!(paths(&run(&store, Some("lib/"), Page::default()).unwrap()), ["lib/b.rs"]);
    }

    #[test]
    fn pages_by_limit() {
        let (_dir, store) = fixture();
        let first = run(&store, None, Page { limit: 1, ..Page::default() }).unwrap();
        assert_eq!(paths(&first), ["lib/b.rs"]);
        assert_eq!((first.next_cursor.as_deref(), first.truncated), (Some("1:lib/b.rs"), false));
        let second = run(&store, None, Page { limit: 1, cursor: first.next_cursor, ..Page::default() }).unwrap();
        assert_eq!(paths(&second), ["src/a.rs"]);
        assert_eq!(second.next_cursor, None);
    }

    /// The paths on the one-file page after the first, with `change` made to the index between.
    fn second_page_after(change: impl FnOnce(&mut SnapshotStore)) -> Vec<String> {
        let (_dir, mut store) = fixture();
        let first = run(&store, None, Page { limit: 1, ..Page::default() }).unwrap();
        assert_eq!(paths(&first), ["lib/b.rs"]);
        change(&mut store);
        let second = run(&store, None, Page { limit: 1, cursor: first.next_cursor, ..Page::default() }).unwrap();
        paths(&second).into_iter().map(str::to_string).collect()
    }

    #[test]
    fn a_removed_file_before_the_cursor_skips_nothing() {
        let got = second_page_after(|store| store.apply(&[], &["lib/b.rs".into()]).unwrap());
        assert_eq!(got, ["src/a.rs"]);
    }

    #[test]
    fn an_added_file_before_the_cursor_repeats_nothing() {
        let got = second_page_after(|store| store.apply(&[index("aaa.rs", B, vec![])], &[]).unwrap());
        assert_eq!(got, ["src/a.rs"]);
    }

    #[test]
    fn keeps_to_the_token_budget() {
        let (_dir, store) = fixture();
        let tiny = run(&store, None, Page { max_tokens: 1, ..Page::default() }).unwrap();
        assert_eq!(tiny.items.len(), 1);
        assert!(tiny.truncated);
        assert!(tiny.items[0].top_level.is_empty());
        assert_eq!(tiny.items[0].symbols, 1);
        assert_eq!(tiny.next_cursor.as_deref(), Some("1:lib/b.rs"));
        // Room for the first file only: the second is left for the next page.
        let one = CharsDiv4.count("lib/b.rs rust 1 1 other");
        let cut = run(&store, None, Page { max_tokens: one, ..Page::default() }).unwrap();
        assert_eq!(cut.items.len(), 1);
        assert_eq!(cut.items[0].top_level, ["other"]);
        assert_eq!((cut.next_cursor.as_deref(), cut.truncated), (Some("1:lib/b.rs"), true));
    }

    #[test]
    fn refuses_a_bad_cursor() {
        let (_dir, store) = fixture();
        let at = |cursor: &str| Page { cursor: Some(cursor.into()), ..Page::default() };
        for bad in ["x", "1", "q:lib/b.rs"] {
            assert!(matches!(run(&store, None, at(bad)), Err(Error::InvalidArgs(_))), "{bad}");
        }
        assert!(matches!(run(&store, Some("src/"), at("1:lib/b.rs")), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn a_cursor_splits_at_the_first_colon() {
        assert_eq!(decode(&encode(3, "a:b.rs")).unwrap(), (3, "a:b.rs".to_string()));
    }
}
