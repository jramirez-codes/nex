//! Test fixtures for the query and tool tests: the Rust fixture repository (or a few given
//! files) in a temporary directory, indexed with the real indexer, and helpers ([`node`],
//! [`file_index`], [`write_files`]) for tests that build their index by hand.

use std::path::Path;

use crate::ctx::Ctx;
use crate::index::index_repo;
use crate::lang::Languages;
use crate::model::{FileIndex, FileRecord, Node, NodeKind, Span, node_id};
use crate::store::SnapshotStore;

/// The Rust fixture repo (`tests/fixtures/rust`): `src/lib.rs`, `src/parser.rs`, `src/util.rs`.
pub const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rust");

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// The node whose text runs from `start` through the next `end` after it.
#[allow(clippy::too_many_arguments)]
pub fn node(file: &str, src: &str, kind: NodeKind, qual: &str, n: usize, start: &str, end: &str, doc: Option<&str>) -> Node {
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

/// The index entry of a Rust file `path` holding `src` and `nodes`, as `Store::apply` takes.
pub fn file_index(path: &str, src: &str, nodes: Vec<Node>) -> FileIndex {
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

/// Write the `(path, source)` files under `dir`, making their directories.
pub fn write_files(dir: &Path, files: &[(&str, &str)]) {
    for (path, src) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, src).unwrap();
    }
}

fn indexed(dir: tempfile::TempDir) -> (tempfile::TempDir, SnapshotStore) {
    let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
    index_repo(dir.path(), &mut store, &Languages::all()).unwrap();
    (dir, store)
}

/// A copy of the Rust fixture repo, indexed. Keep the `TempDir` alive while using the store.
pub fn fixture() -> (tempfile::TempDir, SnapshotStore) {
    let dir = tempfile::tempdir().unwrap();
    copy(Path::new(FIXTURE), dir.path());
    indexed(dir)
}

/// A repository of the given `(path, source)` files, indexed. For shapes the fixture lacks,
/// such as recursion and call cycles.
pub fn repo(files: &[(&str, &str)]) -> (tempfile::TempDir, SnapshotStore) {
    let dir = tempfile::tempdir().unwrap();
    write_files(dir.path(), files);
    indexed(dir)
}

/// [`fixture`] as a tool context.
pub fn fixture_ctx() -> (tempfile::TempDir, Ctx) {
    let (dir, store) = fixture();
    (dir, Ctx::new(Box::new(store)))
}

/// [`repo`] as a tool context.
pub fn repo_ctx(files: &[(&str, &str)]) -> (tempfile::TempDir, Ctx) {
    let (dir, store) = repo(files);
    (dir, Ctx::new(Box::new(store)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixtures_are_indexed() {
        let (_dir, ctx) = fixture_ctx();
        assert_eq!(ctx.store.counts().unwrap().files, 3);
        let (_dir, ctx) = repo_ctx(&[("src/lib.rs", "pub fn a() { b() }\npub fn b() { a() }\n")]);
        let edges = ctx.store.edges_from("src/lib.rs::a", None, 10).unwrap();
        assert_eq!(edges.iter().map(|e| e.to.as_str()).collect::<Vec<_>>(), ["src/lib.rs::b"]);
    }
}
