//! Indexing a repository: walk it (respecting `.gitignore`), extract each changed file's
//! symbols and references in parallel, store them, then resolve the references into edges.
//! Incremental: a file whose blake3 hash and extractor fingerprint match the stored ones is
//! skipped.
//!
//! ```text
//! index/
//!   mod.rs      index_repo (the whole run), update_files (a few files), IndexStats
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
use walk::SourceFile;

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
    let stored = store.file_records()?;
    let (upserts, unreadable) = extract_changed(&files, &stored, langs)?;
    let present: HashSet<&str> = files.iter().map(|f| f.rel.as_str()).filter(|f| !unreadable.iter().any(|u| u == f)).collect();
    let mut removals: Vec<String> = stored.keys().filter(|path| !present.contains(path.as_str())).cloned().collect();
    removals.sort();
    finish(store, langs, &upserts, &removals, files.len(), start)
}

/// Bring only the files at `paths` (repository-relative, `/`-separated) up to date: extract the
/// changed ones again and drop the ones gone from disk. For a file a tool found changed since it
/// was indexed, without walking the whole repository.
pub fn update_files(root: &Path, store: &mut dyn Store, langs: &Languages, paths: &[String]) -> Result<IndexStats> {
    let start = Instant::now();
    let stored = store.file_records()?;
    let mut files = Vec::new();
    let mut removals = Vec::new();
    for rel in paths {
        match walk::source_file_at(root, rel, langs) {
            Some(file) => files.push(file),
            None if stored.contains_key(rel) => removals.push(rel.clone()),
            None => {}
        }
    }
    let (upserts, unreadable) = extract_changed(&files, &stored, langs)?;
    removals.extend(unreadable.into_iter().filter(|f| stored.contains_key(f)));
    finish(store, langs, &upserts, &removals, files.len(), start)
}

/// What extracting one file came to.
enum Extracted {
    Unchanged,
    Changed(FileIndex),
    /// It couldn't be read (permissions, or gone mid-run): dropped from the index if it was in.
    Unreadable(String),
}

/// Extract, in parallel, those of `files` whose contents or extractor differ from `stored`.
/// Returns them, and the paths of the files that couldn't be read.
fn extract_changed(files: &[SourceFile], stored: &HashMap<String, FileRecord>, langs: &Languages) -> Result<(Vec<FileIndex>, Vec<String>)> {
    // Each language's query compiled once, and its extractor fingerprint.
    let mut parsers: HashMap<&'static str, (&dyn Language, tree_sitter::Query, String)> = HashMap::new();
    for file in files {
        if let Some(lang) = langs.get(file.lang)
            && !parsers.contains_key(file.lang)
        {
            let query =
                tree_sitter::Query::new(&lang.grammar(), lang.tags_query()).map_err(|e| Error::Query { lang: lang.id(), msg: e.to_string() })?;
            parsers.insert(file.lang, (lang, query, extract::extractor_fingerprint(lang)));
        }
    }

    let results: Vec<Extracted> = files
        .par_iter()
        .map(|f| {
            let Some((lang, query, fingerprint)) = parsers.get(f.lang) else {
                return Ok(Extracted::Unchanged);
            };
            let Ok(bytes) = std::fs::read(&f.abs) else {
                return Ok(Extracted::Unreadable(f.rel.clone()));
            };
            let hash = extract::content_hash(&bytes);
            if stored.get(&f.rel).is_some_and(|r| r.hash == hash && &r.extractor == fingerprint) {
                return Ok(Extracted::Unchanged);
            }
            match extract::extract_with_query(&f.rel, &bytes, *lang, query) {
                Ok(index) => Ok(Extracted::Changed(index)),
                // Still listed, without symbols, and not parsed again until it changes.
                Err(Error::Parse { .. }) => {
                    Ok(Extracted::Changed(FileIndex { file: Some(extract::file_record(&f.rel, &bytes, *lang)), ..FileIndex::default() }))
                }
                Err(e) => Err(e),
            }
        })
        .collect::<Result<_>>()?;
    // `files` is sorted by path and the parallel map keeps its order.
    let mut changed = Vec::new();
    let mut unreadable = Vec::new();
    for result in results {
        match result {
            Extracted::Unchanged => {}
            Extracted::Changed(index) => changed.push(index),
            Extracted::Unreadable(path) => unreadable.push(path),
        }
    }
    Ok((changed, unreadable))
}

/// Store `upserts` and `removals`, then resolve the edges again if anything changed since they
/// last were (this run, or an earlier one stopped between the two steps).
fn finish(
    store: &mut dyn Store,
    langs: &Languages,
    upserts: &[FileIndex],
    removals: &[String],
    scanned: usize,
    start: Instant,
) -> Result<IndexStats> {
    if !upserts.is_empty() || !removals.is_empty() {
        store.apply(upserts, removals)?;
    }
    if store.edges_stale()? {
        let edges = resolve::resolve_at(store.root(), &store.node_keys()?, &store.raw_refs()?, langs);
        store.replace_edges(&edges)?;
    }
    let counts = store.counts()?;
    Ok(IndexStats { scanned, reindexed: upserts.len(), removed: removals.len(), nodes: counts.nodes, edges: counts.edges, elapsed: start.elapsed() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SnapshotStore;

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

    fn calls_helper(store: &SnapshotStore) -> bool {
        let edges = store.edges_from("src/lib.rs::Config::new", None, 100).unwrap();
        edges.iter().any(|e| e.to == "src/util.rs::helper")
    }

    #[test]
    fn indexing_is_incremental() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        copy(Path::new(FIXTURE), root);
        let mut store = SnapshotStore::open_in_memory(root).unwrap();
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

    /// Rust with another tags query: what a later change to rust.scm looks like to the index.
    struct EditedRust;

    impl Language for EditedRust {
        fn id(&self) -> &'static str {
            "rust"
        }
        fn extensions(&self) -> &'static [&'static str] {
            &["rs"]
        }
        fn grammar(&self) -> tree_sitter::Language {
            crate::lang::rust::Rust.grammar()
        }
        fn tags_query(&self) -> &'static str {
            "(function_item name: (identifier) @name) @definition.function"
        }
    }

    #[test]
    fn a_changed_query_extracts_unchanged_files_again() {
        let dir = tempfile::tempdir().unwrap();
        copy(Path::new(FIXTURE), dir.path());
        let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
        index_repo(dir.path(), &mut store, &Languages::all()).unwrap();
        let edited = Languages::from_vec(vec![Box::new(EditedRust)]);
        let again = index_repo(dir.path(), &mut store, &edited).unwrap();
        assert_eq!(again.reindexed, 3);
        assert!(store.node("src/parser.rs::Parser").unwrap().is_none(), "the new query has no structs");
        assert_eq!(index_repo(dir.path(), &mut store, &edited).unwrap().reindexed, 0);
    }

    #[test]
    fn edges_left_stale_by_an_interrupted_run_are_resolved_by_the_next() {
        let dir = tempfile::tempdir().unwrap();
        copy(Path::new(FIXTURE), dir.path());
        let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
        let langs = Languages::all();
        let first = index_repo(dir.path(), &mut store, &langs).unwrap();
        // As if a run stored files and was killed before resolving: no edges, marked stale.
        store.replace_edges(&[]).unwrap();
        store.apply(&[], &[]).unwrap();
        let next = index_repo(dir.path(), &mut store, &langs).unwrap();
        assert_eq!(next.reindexed, 0);
        assert_eq!(next.edges, first.edges);
        assert!(calls_helper(&store));
    }

    #[test]
    fn update_files_touches_only_the_given_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        copy(Path::new(FIXTURE), root);
        let mut store = SnapshotStore::open_in_memory(root).unwrap();
        let langs = Languages::all();
        index_repo(root, &mut store, &langs).unwrap();

        let util = root.join("src").join("util.rs");
        std::fs::write(&util, format!("{}\npub fn added() {{}}\n", std::fs::read_to_string(&util).unwrap())).unwrap();
        // A new file nobody asked about stays out.
        std::fs::write(root.join("src").join("new.rs"), "pub fn fresh() {}\n").unwrap();
        let paths = |p: &[&str]| p.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        let updated = update_files(root, &mut store, &langs, &paths(&["src/util.rs", "src/lib.rs"])).unwrap();
        assert_eq!((updated.reindexed, updated.removed), (1, 0));
        assert!(store.node("src/util.rs::added").unwrap().is_some());
        assert!(store.file("src/new.rs").unwrap().is_none());
        assert!(calls_helper(&store));

        std::fs::remove_file(&util).unwrap();
        let removed = update_files(root, &mut store, &langs, &paths(&["src/util.rs", "no/such.rs"])).unwrap();
        assert_eq!((removed.reindexed, removed.removed), (0, 1));
        assert!(store.file("src/util.rs").unwrap().is_none());
        assert!(!calls_helper(&store));
    }
}
