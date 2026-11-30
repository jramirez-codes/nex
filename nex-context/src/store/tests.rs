//! [`SnapshotStore`] on disk: persistence, incremental indexing, recovery from crashes and bad
//! files, and several writers and readers (threads standing in for processes) on one index.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::index::index_repo;
use crate::lang::Languages;
use crate::model::{Edge, EdgeKind, FileIndex, FileRecord, Node, NodeKind, RawRef, Span, node_id};
use crate::store::format::{self, FORMAT_VERSION};
use crate::store::{SnapshotStore, Store, StoreCounts, default_index_path};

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

/// A temporary copy of the Rust fixture repository and the default index path in it.
fn fixture_repo() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    copy(Path::new(FIXTURE), dir.path());
    let db = default_index_path(dir.path());
    (dir, db)
}

/// One file `path` holding one function `name`, which calls `helper`.
fn file(path: &str, name: &str, hash: &str) -> FileIndex {
    FileIndex {
        file: Some(FileRecord { path: path.into(), lang: "rust".into(), hash: hash.into(), extractor: "x1".into(), bytes: 10, lines: 1, tokens: 3 }),
        nodes: vec![Node {
            id: node_id(path, name, 0),
            kind: NodeKind::Function,
            name: name.into(),
            qual_name: name.into(),
            file: path.into(),
            span: Span { start_line: 1, end_line: 1, start_byte: 0, end_byte: 10 },
            signature: format!("fn {name}()"),
            doc: None,
        }],
        refs: vec![RawRef {
            kind: EdgeKind::Calls,
            from: node_id(path, name, 0),
            name: "helper".into(),
            qualifier: None,
            file: path.into(),
            line: 1,
        }],
    }
}

#[test]
fn the_index_round_trips_through_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let edge = Edge { kind: EdgeKind::Calls, from: "a.rs::a".into(), to: "b.rs::b".into(), confidence: 0.75 };
    {
        let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
        assert_eq!(s.path(), Some(db.as_path()));
        s.apply(&[file("a.rs", "a", "h1"), file("b.rs", "b", "h2")], &[]).unwrap();
        s.replace_edges(std::slice::from_ref(&edge)).unwrap();
    }
    assert_eq!(std::fs::read_to_string(dir.path().join(".nex-context/.gitignore")).unwrap(), "*\n");
    let s = SnapshotStore::open(dir.path(), &db).unwrap();
    assert_eq!(s.counts().unwrap(), StoreCounts { files: 2, nodes: 2, edges: 1 });
    assert_eq!(s.file_records().unwrap()["b.rs"].hash, "h2");
    assert_eq!(s.node("a.rs::a").unwrap().unwrap().signature, "fn a()");
    assert_eq!(s.edges_to("b.rs::b", None, 10).unwrap(), [edge.clone()]);
    assert_eq!(s.edges_from("a.rs::a", Some(EdgeKind::Calls), 10).unwrap(), [edge]);
    assert_eq!(s.raw_refs().unwrap().len(), 2);
    assert!(!s.edges_stale().unwrap());
}

#[test]
fn an_index_outside_the_default_dir_gets_no_gitignore() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = SnapshotStore::open(dir.path(), &dir.path().join("elsewhere/i.snap")).unwrap();
    s.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    assert!(!dir.path().join("elsewhere/.gitignore").exists());
    assert!(dir.path().join("elsewhere/i.snap").exists());
}

#[test]
fn reindexing_is_incremental_across_processes() {
    let (dir, db) = fixture_repo();
    let root = dir.path();
    let langs = Languages::all();
    let first = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    assert_eq!((first.scanned, first.reindexed), (3, 3));
    assert!(first.edges > 0);

    // A new process (a fresh store on the same file) has nothing to do.
    let second = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    assert_eq!((second.reindexed, second.removed), (0, 0));
    assert_eq!((second.nodes, second.edges), (first.nodes, first.edges));

    let util = root.join("src/util.rs");
    std::fs::write(&util, format!("{}\npub fn added() {{}}\n", std::fs::read_to_string(&util).unwrap())).unwrap();
    let edited = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    assert_eq!((edited.reindexed, edited.removed), (1, 0));
    assert!(SnapshotStore::open(root, &db).unwrap().node("src/util.rs::added").unwrap().is_some());
}

#[test]
fn a_removed_file_leaves_the_index() {
    let (dir, db) = fixture_repo();
    let root = dir.path();
    let langs = Languages::all();
    index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    std::fs::remove_file(root.join("src/util.rs")).unwrap();
    let run = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    assert_eq!((run.scanned, run.reindexed, run.removed), (2, 0, 1));
    let s = SnapshotStore::open(root, &db).unwrap();
    assert!(s.file("src/util.rs").unwrap().is_none());
    assert!(s.nodes_in_file("src/util.rs").unwrap().is_empty());
    assert!(s.raw_refs().unwrap().iter().all(|r| r.file != "src/util.rs"));
    assert!(s.edges_to("src/util.rs::helper", None, 10).unwrap().is_empty());
}

#[test]
fn a_crash_between_apply_and_replace_edges_leaves_the_edges_stale() {
    let (dir, db) = fixture_repo();
    let root = dir.path();
    let langs = Languages::all();
    let first = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    {
        // As if a run stored its files and was killed before resolving.
        let mut s = SnapshotStore::open(root, &db).unwrap();
        s.replace_edges(&[]).unwrap();
        s.apply(&[], &[]).unwrap();
    }
    let s = SnapshotStore::open(root, &db).unwrap();
    assert!(s.edges_stale().unwrap());
    assert_eq!(s.counts().unwrap().edges, 0);
    let next = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    assert_eq!((next.reindexed, next.edges), (0, first.edges));
    assert!(!SnapshotStore::open(root, &db).unwrap().edges_stale().unwrap());
}

/// Index the fixture, spoil the file with `spoil`, and check the next run starts over.
fn bad_file_means_a_full_reindex(spoil: impl FnOnce(&mut Vec<u8>)) {
    let (dir, db) = fixture_repo();
    let root = dir.path();
    let langs = Languages::all();
    let first = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    let mut bytes = std::fs::read(&db).unwrap();
    spoil(&mut bytes);
    std::fs::write(&db, bytes).unwrap();

    let s = SnapshotStore::open(root, &db).unwrap();
    assert_eq!(s.counts().unwrap(), StoreCounts::default(), "a bad file reads as an empty index");
    let again = index_repo(root, &mut SnapshotStore::open(root, &db).unwrap(), &langs).unwrap();
    assert_eq!(again.reindexed, first.scanned);
    assert_eq!((again.nodes, again.edges), (first.nodes, first.edges));
    assert!(matches!(format::read(&db).unwrap(), Some((_, Ok(_)))), "the bad file was replaced");
}

#[test]
fn edges_resolved_from_reads_of_two_snapshots_stay_stale() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut a = SnapshotStore::open(dir.path(), &db).unwrap();
    let mut b = SnapshotStore::open(dir.path(), &db).unwrap();
    a.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    let _counts = a.counts().unwrap();
    // Another process applies between this run's two reads: the refs come from a newer snapshot
    // than the nodes did, so what this run resolves matches neither.
    b.apply(&[file("b.rs", "b", "h")], &[]).unwrap();
    a.sync().unwrap();
    let _refs = a.raw_refs().unwrap();
    a.replace_edges(&[]).unwrap();
    assert!(SnapshotStore::open(dir.path(), &db).unwrap().edges_stale().unwrap());
}

#[test]
fn a_running_store_keeps_its_index_when_the_file_goes_bad() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
    s.apply(&[file("a.rs", "a", "h"), file("b.rs", "b", "h")], &[]).unwrap();
    // Another version's binary (or a disk fault) leaves a file this one can't read.
    let mut bytes = std::fs::read(&db).unwrap();
    bytes[8..12].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    std::fs::write(&db, bytes).unwrap();
    s.sync().unwrap();
    assert_eq!(s.counts().unwrap().files, 2, "still answers from the last good snapshot");
    // Refreshing one file writes the whole index back, not an index of just that file.
    s.apply(&[file("a.rs", "a", "h2")], &[]).unwrap();
    let fresh = SnapshotStore::open(dir.path(), &db).unwrap();
    assert_eq!(fresh.counts().unwrap().files, 2);
    assert_eq!(fresh.file("a.rs").unwrap().unwrap().hash, "h2");
}

/// Make `dir` read-only (so a write's temporary file can't be created) or writable again.
/// `false` when that can't stop this process (root ignores permissions).
#[cfg(unix)]
fn set_read_only(dir: &Path, read_only: bool) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(if read_only { 0o555 } else { 0o755 })).unwrap();
    // SAFETY: geteuid has no preconditions and can't fail.
    !read_only || unsafe { libc::geteuid() } != 0
}

#[cfg(unix)]
#[test]
fn a_failed_write_over_a_bad_file_keeps_the_last_good_index() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
    s.apply(&[file("a.rs", "a", "h"), file("b.rs", "b", "h")], &[]).unwrap();
    let mut bytes = std::fs::read(&db).unwrap();
    bytes[8..12].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes());
    std::fs::write(&db, bytes).unwrap();
    s.sync().unwrap();
    let index_dir = db.parent().unwrap();
    if !set_read_only(index_dir, true) {
        set_read_only(index_dir, false);
        return;
    }
    let failed = s.apply(&[file("c.rs", "c", "h")], &[]);
    set_read_only(index_dir, false);
    assert!(failed.is_err());
    assert_eq!(s.counts().unwrap().files, 2, "the last good snapshot survives the failed write");
    // The next write still starts from it, not from an empty index.
    s.apply(&[file("c.rs", "c", "h")], &[]).unwrap();
    let fresh = SnapshotStore::open(dir.path(), &db).unwrap();
    assert_eq!(fresh.counts().unwrap().files, 3);
}

#[cfg(unix)]
#[test]
fn a_failed_write_over_a_good_file_reloads_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
    s.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    let index_dir = db.parent().unwrap();
    if !set_read_only(index_dir, true) {
        set_read_only(index_dir, false);
        return;
    }
    let failed = s.apply(&[file("b.rs", "b", "h")], &[]);
    set_read_only(index_dir, false);
    assert!(failed.is_err());
    assert_eq!(s.counts().unwrap().files, 1, "back to what the file holds");
    assert!(s.file("a.rs").unwrap().is_some());
    s.apply(&[file("b.rs", "b", "h")], &[]).unwrap();
    assert_eq!(SnapshotStore::open(dir.path(), &db).unwrap().counts().unwrap().files, 2);
}

#[test]
fn the_sqlite_index_of_earlier_versions_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let old = db.parent().unwrap();
    std::fs::create_dir_all(old).unwrap();
    for f in ["index.db", "index.db-wal", "index.db-shm"] {
        std::fs::write(old.join(f), "x").unwrap();
    }
    SnapshotStore::open(dir.path(), &db).unwrap();
    assert!(!old.join("index.db").exists() && !old.join("index.db-wal").exists() && !old.join("index.db-shm").exists());
}

#[test]
fn a_corrupt_file_means_a_full_reindex() {
    bad_file_means_a_full_reindex(|b| {
        let last = b.len() - 1;
        b[last] ^= 0x55;
    });
    bad_file_means_a_full_reindex(|b| b.truncate(b.len() / 2));
    bad_file_means_a_full_reindex(|b| *b = b"SQLite format 3\0".to_vec());
}

#[test]
fn a_file_of_another_version_means_a_full_reindex() {
    bad_file_means_a_full_reindex(|b| b[8..12].copy_from_slice(&(FORMAT_VERSION + 1).to_le_bytes()));
}

#[test]
fn concurrent_writers_lose_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let writers: Vec<_> = (0..4)
        .map(|w| {
            let (root, db) = (dir.path().to_path_buf(), db.clone());
            std::thread::spawn(move || {
                let mut s = SnapshotStore::open(&root, &db).unwrap();
                for i in 0..10 {
                    s.apply(&[file(&format!("w{w}/f{i}.rs"), "f", "h")], &[]).unwrap();
                    s.replace_edges(&[]).unwrap();
                }
            })
        })
        .collect();
    for w in writers {
        w.join().unwrap();
    }
    let s = SnapshotStore::open(dir.path(), &db).unwrap();
    assert_eq!(s.counts().unwrap(), StoreCounts { files: 40, nodes: 40, edges: 0 });
    assert!(matches!(format::read(&db).unwrap(), Some((_, Ok(snap))) if snap.generation == 40));
    let leftovers: Vec<_> = std::fs::read_dir(db.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "temporary files left: {leftovers:?}");
}

#[test]
fn concurrent_index_runs_agree_with_a_single_run() {
    let (dir, db) = fixture_repo();
    let root = dir.path().to_path_buf();
    let runs: Vec<_> = (0..3)
        .map(|_| {
            let (root, db) = (root.clone(), db.clone());
            std::thread::spawn(move || index_repo(&root, &mut SnapshotStore::open(&root, &db).unwrap(), &Languages::all()).unwrap())
        })
        .collect();
    for r in runs {
        r.join().unwrap();
    }
    // Whatever the interleaving, one more run settles the index (a run that lost a race leaves
    // the edges stale rather than wrong) and has no files left to parse.
    let settle = index_repo(&root, &mut SnapshotStore::open(&root, &db).unwrap(), &Languages::all()).unwrap();
    assert_eq!(settle.reindexed, 0);
    let (fresh_dir, fresh_db) = fixture_repo();
    let single = index_repo(fresh_dir.path(), &mut SnapshotStore::open(fresh_dir.path(), &fresh_db).unwrap(), &Languages::all()).unwrap();
    assert_eq!((settle.nodes, settle.edges), (single.nodes, single.edges));
    assert!(!SnapshotStore::open(&root, &db).unwrap().edges_stale().unwrap());
}

#[test]
fn a_reader_sees_whole_snapshots_and_picks_up_new_ones() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut writer = SnapshotStore::open(dir.path(), &db).unwrap();
    writer.apply(&[file("f0.rs", "f", "h")], &[]).unwrap();
    let reader = SnapshotStore::open(dir.path(), &db).unwrap();
    assert_eq!(reader.counts().unwrap().files, 1);

    let done = Arc::new(AtomicBool::new(false));
    let watcher = {
        let (root, db, done) = (dir.path().to_path_buf(), db.clone(), done.clone());
        std::thread::spawn(move || {
            // Every snapshot written holds n files, n nodes and n raw references, and n only
            // grows: a reader must never see anything else.
            let reader = SnapshotStore::open(&root, &db).unwrap();
            let mut last = 0;
            let mut reads = 0;
            while !done.load(Ordering::Acquire) || reads == 0 {
                reader.sync().unwrap();
                let c = reader.counts().unwrap();
                assert_eq!(c.files, c.nodes, "a partial snapshot: {c:?}");
                assert!(c.files >= last, "went back from {last} to {}", c.files);
                last = c.files;
                match format::read(&db).unwrap() {
                    Some((_, Ok(snap))) => assert_eq!(snap.files.len(), snap.refs.len()),
                    other => panic!("the file was unreadable mid-write: {:?}", other.map(|(_, r)| r.err())),
                }
                reads += 1;
            }
            last
        })
    };
    for i in 1..50 {
        writer.apply(&[file(&format!("f{i}.rs"), "f", "h")], &[]).unwrap();
    }
    done.store(true, Ordering::Release);
    let seen = watcher.join().unwrap();
    assert!(seen >= 1);
    // A store opened before the writes (as `serve` is) sees the latest snapshot once synced.
    reader.sync().unwrap();
    assert_eq!(reader.counts().unwrap().files, 50);
}

#[test]
fn reads_see_another_writers_change_only_after_sync() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let a = SnapshotStore::open(dir.path(), &db).unwrap();
    let mut b = SnapshotStore::open(dir.path(), &db).unwrap();
    b.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    assert!(a.file("a.rs").unwrap().is_none());
    a.sync().unwrap();
    assert!(a.file("a.rs").unwrap().is_some());
}

#[test]
fn a_write_after_another_writer_keeps_both_changes() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut a = SnapshotStore::open(dir.path(), &db).unwrap();
    let mut b = SnapshotStore::open(dir.path(), &db).unwrap();
    a.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    b.apply(&[file("b.rs", "b", "h")], &[]).unwrap();
    // And again from `a`, whose own snapshot is now the older one.
    a.apply(&[file("c.rs", "c", "h")], &[]).unwrap();
    let fresh = SnapshotStore::open(dir.path(), &db).unwrap();
    assert_eq!(fresh.counts().unwrap(), StoreCounts { files: 3, nodes: 3, edges: 0 });
}

#[test]
fn a_write_from_the_latest_snapshot_skips_the_reread() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
    s.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    s.apply(&[file("b.rs", "b", "h")], &[]).unwrap();
    assert_eq!(s.counts().unwrap(), StoreCounts { files: 2, nodes: 2, edges: 0 });
    assert!(matches!(format::read(&db).unwrap(), Some((_, Ok(snap))) if snap.files.len() == 2 && snap.generation == 2));
}

#[test]
fn apply_and_resolve_leaves_current_edges() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
    // `a.rs`'s function calls `helper`, which `b.rs` defines.
    s.apply_and_resolve(&[file("a.rs", "a", "h"), file("b.rs", "helper", "h")], &[], &Languages::all()).unwrap();
    let fresh = SnapshotStore::open(dir.path(), &db).unwrap();
    for store in [&s, &fresh] {
        assert!(!store.edges_stale().unwrap());
        let edges = store.edges_from("a.rs::a", Some(EdgeKind::Calls), 10).unwrap();
        assert_eq!(edges.iter().map(|e| e.to.as_str()).collect::<Vec<_>>(), ["b.rs::helper"]);
    }
}

#[test]
fn a_killed_writers_temp_file_is_swept_by_the_next_write() {
    let dir = tempfile::tempdir().unwrap();
    let db = default_index_path(dir.path());
    let mut s = SnapshotStore::open(dir.path(), &db).unwrap();
    let stale = db.with_file_name(".index.snap.tmp-1-1");
    let other = db.with_file_name("other.tmp-1");
    std::fs::write(&stale, "half a snapshot").unwrap();
    std::fs::write(&other, "x").unwrap();
    s.apply(&[file("a.rs", "a", "h")], &[]).unwrap();
    assert!(!stale.exists());
    assert!(other.exists());
    assert_eq!(SnapshotStore::open(dir.path(), &db).unwrap().counts().unwrap().files, 1);
}

/// Resident memory of this process in KiB (Linux), for the bench.
fn rss_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?.trim().trim_end_matches("kB").trim().parse().ok()
}

/// Where the bench's child process finds the index to load.
const BENCH_DB: &str = "NEX_CONTEXT_BENCH_DB";

/// `cargo test -p nex-context --release --lib -- --ignored --nocapture bench_index_this_repo`
#[test]
#[ignore = "a benchmark: indexes the whole nex repository"]
fn bench_index_this_repo() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("index.snap");
    let langs = Languages::all();

    let stats = index_repo(repo, &mut SnapshotStore::open(repo, &db).unwrap(), &langs).unwrap();
    let again = index_repo(repo, &mut SnapshotStore::open(repo, &db).unwrap(), &langs).unwrap();
    assert_eq!(again.reindexed, 0);
    eprintln!(
        "indexed {} files ({} nodes, {} edges) in {:?}; reindex with nothing changed {:?}; snapshot {} KiB",
        stats.scanned,
        stats.nodes,
        stats.edges,
        stats.elapsed,
        again.elapsed,
        std::fs::metadata(&db).unwrap().len() / 1024
    );
    // Load it in a fresh process, so memory freed by indexing doesn't hide what loading takes.
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "store::tests::bench_load", "--ignored", "--nocapture"])
        .env(BENCH_DB, &db)
        .status()
        .unwrap();
    assert!(status.success());
}

/// The bench's second half, run by [`bench_index_this_repo`] in a child process.
#[test]
#[ignore = "run by bench_index_this_repo"]
fn bench_load() {
    let Some(db) = std::env::var_os(BENCH_DB) else { return };
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let before = rss_kib();
    let start = Instant::now();
    let store = SnapshotStore::open(repo, Path::new(&db)).unwrap();
    let counts = store.counts().unwrap();
    let load = start.elapsed();
    let after = rss_kib();
    let start = Instant::now();
    let found = store.nodes_named("index_repo", None, 10).unwrap().len();
    let lookup = start.elapsed();
    let rss = after.zip(before).map_or("n/a (Linux only)".to_string(), |(a, b)| format!("+{} KiB", a.saturating_sub(b)));
    eprintln!(
        "loaded {} files, {} nodes, {} edges in {load:?}; RSS {rss}; nodes_named {lookup:?} ({found} found)",
        counts.files, counts.nodes, counts.edges
    );
}
