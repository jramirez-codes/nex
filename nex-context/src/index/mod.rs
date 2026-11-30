//! Indexing a repository: walk it (respecting `.gitignore`), extract each changed file's
//! symbols and references in parallel, store them, then resolve the references into edges.
//! Incremental: a file whose blake3 hash matches the stored one is skipped.
//!
//! ```text
//! index/
//!   mod.rs      index_repo: the whole run, and its IndexStats
//!   walk.rs     which files to index (the `ignore` crate) and their languages
//!   extract.rs  one file → FileIndex, with a tree-sitter tags query
//!   resolve.rs  raw references → edges, by name and scope, with a confidence
//! ```

pub mod extract;
pub mod resolve;
pub mod walk;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

use rayon::prelude::*;

use crate::lang::{Language, Languages};
use crate::model::{FileIndex, FileRecord};
use crate::store::Store;
use crate::{Error, Result};

/// Files larger than this are skipped: they are mostly generated or data.
pub const MAX_FILE_BYTES: u64 = 1 << 20;

/// What an [`index_repo`] run did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IndexStats {
    /// Source files found by the walk.
    pub scanned: usize,
    /// Of those, the new or changed files that were parsed again.
    pub reindexed: usize,
    /// Files in the index that are gone from disk (or no longer indexable).
    pub removed: usize,
    /// Nodes and edges in the index afterwards.
    pub nodes: usize,
    pub edges: usize,
    pub elapsed: Duration,
}

/// Bring `store`'s index of the repository at `root` up to date.
pub fn index_repo(root: &Path, store: &mut dyn Store, langs: &Languages) -> Result<IndexStats> {
    let start = Instant::now();
    let files = walk::walk(root, langs)?;
    let stored = store.file_hashes()?;

    let mut parsers: HashMap<&'static str, (&dyn Language, tree_sitter::Query)> = HashMap::new();
    for file in &files {
        if let Some(lang) = langs.get(file.lang)
            && !parsers.contains_key(file.lang)
        {
            let query =
                tree_sitter::Query::new(&lang.grammar(), lang.tags_query()).map_err(|e| Error::Query { lang: lang.id(), msg: e.to_string() })?;
            parsers.insert(file.lang, (lang, query));
        }
    }

    let changed: Vec<Option<FileIndex>> = files
        .par_iter()
        .map(|f| {
            let Some((lang, query)) = parsers.get(f.lang) else {
                return Ok(None);
            };
            // A file that can't be read is skipped.
            let Ok(bytes) = std::fs::read(&f.abs) else {
                return Ok(None);
            };
            let hash = extract::content_hash(&bytes);
            if stored.get(&f.rel) == Some(&hash) {
                return Ok(None);
            }
            match extract::extract_with_query(&f.rel, &bytes, *lang, query) {
                Ok(index) => Ok(Some(index)),
                // Still listed, without symbols, and not parsed again until it changes.
                Err(Error::Parse { .. }) => Ok(Some(FileIndex {
                    file: Some(FileRecord {
                        path: f.rel.clone(),
                        lang: f.lang.to_string(),
                        hash,
                        bytes: bytes.len() as u64,
                        lines: bytes.split_inclusive(|&b| b == b'\n').count() as u32,
                    }),
                    ..FileIndex::default()
                })),
                Err(e) => Err(e),
            }
        })
        .collect::<Result<_>>()?;
    // `files` is sorted by path and the parallel map keeps its order.
    let upserts: Vec<FileIndex> = changed.into_iter().flatten().collect();

    let present: HashSet<&str> = files.iter().map(|f| f.rel.as_str()).collect();
    let mut removals: Vec<String> = stored.keys().filter(|path| !present.contains(path.as_str())).cloned().collect();
    removals.sort();

    if !upserts.is_empty() || !removals.is_empty() {
        store.apply(&upserts, &removals)?;
        let edges = resolve::resolve(&store.node_keys()?, &store.raw_refs()?);
        store.replace_edges(&edges)?;
    }

    let counts = store.counts()?;
    Ok(IndexStats {
        scanned: files.len(),
        reindexed: upserts.len(),
        removed: removals.len(),
        nodes: counts.nodes,
        edges: counts.edges,
        elapsed: start.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SqliteStore;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rust");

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

    fn calls_helper(store: &SqliteStore) -> bool {
        let edges = store.edges_from("src/lib.rs::Config::new", None, 100).unwrap();
        edges.iter().any(|e| e.to == "src/util.rs::helper")
    }

    #[test]
    fn indexing_is_incremental() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        copy(Path::new(FIXTURE), root);
        let mut store = SqliteStore::open_in_memory(root).unwrap();
        let langs = Languages::all();

        let first = index_repo(root, &mut store, &langs).unwrap();
        assert_eq!((first.scanned, first.reindexed, first.removed), (3, 3, 0));
        assert!(first.nodes > 0 && first.edges > 0);
        assert!(calls_helper(&store));

        let second = index_repo(root, &mut store, &langs).unwrap();
        assert_eq!((second.scanned, second.reindexed, second.removed), (3, 0, 0));
        assert_eq!((second.nodes, second.edges), (first.nodes, first.edges));

        let util = root.join("src").join("util.rs");
        let mut source = std::fs::read_to_string(&util).unwrap();
        source.push_str("\npub fn added() {}\n");
        std::fs::write(&util, source).unwrap();
        let edited = index_repo(root, &mut store, &langs).unwrap();
        assert_eq!((edited.reindexed, edited.removed), (1, 0));
        assert!(store.node("src/util.rs::added").unwrap().is_some());
        assert!(calls_helper(&store));

        std::fs::remove_file(&util).unwrap();
        let deleted = index_repo(root, &mut store, &langs).unwrap();
        assert_eq!((deleted.scanned, deleted.reindexed, deleted.removed), (2, 0, 1));
        assert!(store.nodes_in_file("src/util.rs").unwrap().is_empty());
        assert!(!calls_helper(&store));
    }
}
