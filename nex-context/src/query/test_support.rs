//! Test fixtures for the query and tool tests: the Rust fixture repository (or a few given
//! files) in a temporary directory, indexed with the real indexer.

use std::path::Path;

use crate::ctx::Ctx;
use crate::index::index_repo;
use crate::lang::Languages;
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
    for (path, src) in files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, src).unwrap();
    }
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
