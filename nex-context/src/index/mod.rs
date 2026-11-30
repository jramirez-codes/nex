//! Indexing a repository: walk it (respecting `.gitignore`), extract each changed file's
//! symbols and references in parallel, store them, then resolve the references into edges.
//! Incremental: a file whose blake3 hash and extractor fingerprint match the stored ones is
//! skipped, a language's tags query is compiled only when a file of it is extracted (and then
//! cached for the process), and only the references a change can affect are resolved again
//! ([`resolve::resolve_changed`]).
//!
//! ```text
//! index/
//!   mod.rs      index_repo (the whole run), update_files (a few files), IndexStats
//!   walk.rs     which files to index (the `ignore` crate, in parallel) and their languages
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
    // The languages present, each with its extractor fingerprint.
    let mut parsers: HashMap<&'static str, (&dyn Language, String)> = HashMap::new();
    for file in files {
        if let Some(lang) = langs.get(file.lang) {
            parsers.entry(file.lang).or_insert_with(|| (lang, extract::extractor_fingerprint(lang)));
        }
    }

    let results: Vec<Extracted> = files
        .par_iter()
        .map(|f| {
            let Some((lang, fingerprint)) = parsers.get(f.lang) else {
                return Ok(Extracted::Unchanged);
            };
            let Ok(bytes) = std::fs::read(&f.abs) else {
                return Ok(Extracted::Unreadable(f.rel.clone()));
            };
            let hash = extract::content_hash(&bytes);
            if stored.get(&f.rel).is_some_and(|r| r.hash == hash && &r.extractor == fingerprint) {
                return Ok(Extracted::Unchanged);
            }
            // Compiled here, so a run where nothing changed compiles nothing.
            let query = extract::query_for(*lang)?;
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

/// Store `upserts` and `removals` and resolve the edges again, in one write, if anything changed
/// since they last were (this run, or an earlier one that left them stale).
fn finish(
    store: &mut dyn Store,
    langs: &Languages,
    upserts: &[FileIndex],
    removals: &[String],
    scanned: usize,
    start: Instant,
) -> Result<IndexStats> {
    if !upserts.is_empty() || !removals.is_empty() || store.edges_stale()? || store.go_modules_changed()? {
        store.apply_and_resolve(upserts, removals, langs)?;
    }
    let counts = store.counts()?;
    Ok(IndexStats { scanned, reindexed: upserts.len(), removed: removals.len(), nodes: counts.nodes, edges: counts.edges, elapsed: start.elapsed() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Edge, EdgeKind};
    use crate::store::{SnapshotStore, default_index_path, format};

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

    /// Every edge in the index, by the node it is from.
    fn all_edges(store: &SnapshotStore) -> Vec<Edge> {
        let mut edges = Vec::new();
        for file in store.files(None, 0, usize::MAX).unwrap() {
            for node in store.nodes_in_file(&file.path).unwrap() {
                edges.extend(store.edges_from(&node.id, None, usize::MAX).unwrap());
            }
        }
        edges
    }

    #[test]
    fn incremental_refresh_matches_a_full_index() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        copy(Path::new(FIXTURE), root);
        let mut store = SnapshotStore::open_in_memory(root).unwrap();
        let langs = Languages::all();
        index_repo(root, &mut store, &langs).unwrap();

        let util = root.join("src").join("util.rs");
        let renamed = std::fs::read_to_string(&util).unwrap().replace("fn helper", "fn helper2");
        std::fs::write(&util, format!("{renamed}\npub fn caller() {{\n    helper2();\n}}\n")).unwrap();
        assert_eq!(index_repo(root, &mut store, &langs).unwrap().reindexed, 1);
        assert!(!calls_helper(&store));

        let mut fresh = SnapshotStore::open_in_memory(root).unwrap();
        index_repo(root, &mut fresh, &langs).unwrap();
        assert_eq!(store.counts().unwrap(), fresh.counts().unwrap());
        let edges = all_edges(&store);
        assert_eq!(edges, all_edges(&fresh));
        assert!(edges.iter().any(|e| e.from == "src/util.rs::caller" && e.to == "src/util.rs::helper2"));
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

    #[test]
    fn a_go_mod_change_alone_resolves_everything_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("log")).unwrap();
        std::fs::write(root.join("go.mod"), "module example.com/other\n").unwrap();
        std::fs::write(root.join("log/log.go"), "package log\n\nfunc Printf() {}\n").unwrap();
        std::fs::write(root.join("main.go"), "package main\n\nimport applog \"example.com/app/log\"\n\nfunc internal() { applog.Printf() }\n")
            .unwrap();
        let mut store = SnapshotStore::open_in_memory(root).unwrap();
        let langs = Languages::all();
        let through_import = |store: &SnapshotStore| {
            let edges = store.edges_from("main.go::internal", None, 100).unwrap();
            edges.iter().any(|e| e.to == "log/log.go::Printf" && e.confidence == resolve::CONFIDENCE_IMPORT)
        };
        index_repo(root, &mut store, &langs).unwrap();
        assert!(!through_import(&store), "example.com/app is not this module yet");
        assert!(!store.go_modules_changed().unwrap());

        std::fs::write(root.join("go.mod"), "module example.com/app\n").unwrap();
        assert!(store.go_modules_changed().unwrap());
        let again = index_repo(root, &mut store, &langs).unwrap();
        assert_eq!(again.reindexed, 0, "no Go file changed");
        assert!(through_import(&store), "the edges follow the new go.mod");
        assert!(!store.go_modules_changed().unwrap());
    }

    /// Index a copy of the fixture on disk, then rewrite its snapshot with an edge no resolver
    /// makes, as resolved by `resolver_version`. Returns the repository, the index path and the
    /// edges before the tampering.
    fn tampered_index(resolver_version: u32) -> (tempfile::TempDir, std::path::PathBuf, Vec<Edge>) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        copy(Path::new(FIXTURE), root);
        let db = default_index_path(root);
        let mut store = SnapshotStore::open(root, &db).unwrap();
        index_repo(root, &mut store, &Languages::all()).unwrap();
        let want = sorted_edges(&store);

        let mut snap = format::read(&db).unwrap().unwrap().1.unwrap();
        assert!(!snap.edges_stale);
        let bogus = bogus_edge();
        assert!(snap.nodes.iter().any(|n| n.id == bogus.from) && snap.nodes.iter().any(|n| n.id == bogus.to));
        assert!(!snap.edges.contains(&bogus));
        snap.resolver_version = resolver_version;
        snap.edges.push(bogus_edge());
        format::write_atomic(&db, &format::encode(&snap).unwrap()).unwrap();
        (dir, db, want)
    }

    /// An edge no resolver makes (`run` never names `Token`), between real nodes in files the
    /// tests don't edit, whose references name nothing in the file they do edit: so an
    /// incremental resolve after that edit keeps it, and only a full one drops it.
    fn bogus_edge() -> Edge {
        Edge { kind: EdgeKind::Calls, from: "src/lib.rs::run".into(), to: "src/parser.rs::Token".into(), confidence: 1.0 }
    }

    /// Add a comment at the end of `src/util.rs`: no symbol or edge changes, and not the bogus
    /// edge's files.
    fn edit_util(root: &Path) {
        let util = root.join("src").join("util.rs");
        std::fs::write(&util, format!("{}\n// edited\n", std::fs::read_to_string(&util).unwrap())).unwrap();
    }

    fn sorted_edges(store: &SnapshotStore) -> Vec<Edge> {
        let mut edges = all_edges(store);
        edges.sort_by(|a, b| (&a.from, &a.to).cmp(&(&b.from, &b.to)));
        edges
    }

    fn stored_resolver_version(db: &Path) -> u32 {
        format::read(db).unwrap().unwrap().1.unwrap().resolver_version
    }

    #[test]
    fn edges_of_an_older_resolver_are_all_resolved_again_on_load() {
        let (dir, db, want) = tampered_index(resolve::RESOLVER_VERSION - 1);
        let mut store = SnapshotStore::open(dir.path(), &db).unwrap();
        assert!(store.edges_stale().unwrap());
        let again = index_repo(dir.path(), &mut store, &Languages::all()).unwrap();
        assert_eq!(again.reindexed, 0);
        assert_eq!(sorted_edges(&store), want);
        assert_eq!(stored_resolver_version(&db), resolve::RESOLVER_VERSION);
    }

    #[test]
    fn an_update_on_an_older_resolvers_snapshot_resolves_everything() {
        let (dir, db, want) = tampered_index(resolve::RESOLVER_VERSION - 1);
        edit_util(dir.path());
        let mut store = SnapshotStore::open(dir.path(), &db).unwrap();
        let again = index_repo(dir.path(), &mut store, &Languages::all()).unwrap();
        assert_eq!(again.reindexed, 1);
        assert_eq!(sorted_edges(&store), want);
        assert_eq!(stored_resolver_version(&db), resolve::RESOLVER_VERSION);
    }

    #[test]
    fn edges_of_the_current_resolver_are_kept_incrementally() {
        let (dir, db, _) = tampered_index(resolve::RESOLVER_VERSION);
        edit_util(dir.path());
        let mut store = SnapshotStore::open(dir.path(), &db).unwrap();
        assert!(!store.edges_stale().unwrap());
        // An incremental resolve runs, and keeps what it doesn't redo.
        let again = index_repo(dir.path(), &mut store, &Languages::all()).unwrap();
        assert_eq!(again.reindexed, 1);
        assert!(all_edges(&store).contains(&bogus_edge()));
    }
}
