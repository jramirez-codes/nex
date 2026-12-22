//! Files changing under an explorer: watches, gone folders, changes during a read, and which
//! explorers a file operation makes re-read.

use super::*;

/// A folder with a live watch isn't re-read on the timer: the watch says when it changes.
#[cfg(target_os = "linux")]
#[test]
fn watched_folder_is_not_polled() {
    let dir = fixture("watched");
    let mut b = FileExplorer::new(dir.clone());
    if !b.watched() {
        // The user's inotify instances are used up (other programs): nothing to check.
        std::fs::remove_dir_all(dir).unwrap();
        return;
    }
    b.last_refresh = Instant::now() - b.backend.machine().refresh_interval() * 2;
    assert!(!b.due_by_timer(), "a watched folder is due on the timer");
    // Other tests call `files_changed` (every explorer of the process re-reads then): when one
    // does in between, a re-read says nothing about the timer, so look again.
    let mut quiet = false;
    for _ in 0..10 {
        b.last_refresh = Instant::now() - b.backend.machine().refresh_interval() * 2;
        b.seen_generation = generation(&b.dir);
        b.refresh_if_stale();
        quiet = !b.listing.running();
        if quiet {
            break;
        }
        settle(&mut b);
    }
    assert!(quiet, "a watched folder was re-read on the timer");

    // It is re-read on a slower timer, for what a watch misses (a file growing, a network
    // mount, the folder made again under the same path, which also gets a live watch then).
    b.last_refresh = Instant::now() - WATCHED_REFRESH;
    assert!(b.due_by_timer(), "a watched folder is never re-read on the timer");
    b.refresh_if_stale();
    assert!(b.listing.running());
    settle(&mut b);
    assert!(b.watched());

    b.watch = None;
    b.last_refresh = Instant::now() - b.backend.machine().refresh_interval() * 2;
    assert!(b.due_by_timer());
    b.refresh_if_stale();
    assert!(b.listing.running(), "an unwatched folder wasn't re-read on the timer");
    settle(&mut b);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Moving, renaming or deleting a folder tells the explorers showing it, or a folder inside
/// it (they find it gone), and those showing the folder it was in; not the others.
#[test]
fn gone_items_reach_explorers_inside_them() {
    let dir = fixture("gone-items");
    std::fs::create_dir_all(dir.join("beta/deep")).unwrap();
    let (beta, deep, alpha) = (dir.join("beta"), dir.join("beta/deep"), dir.join("Alpha"));
    let mut told = false;
    for _ in 0..10 {
        let before: Vec<u64> = [&dir, &beta, &deep, &alpha].iter().map(|d| generation(d)).collect();
        crate::file_explorer::fs::transfer::Touched::gone(std::slice::from_ref(&beta)).announce();
        let after: Vec<u64> = [&dir, &beta, &deep, &alpha].iter().map(|d| generation(d)).collect();
        // Other tests call `files_changed` (every folder changes then): look again.
        if after[3] != before[3] {
            continue;
        }
        assert!(after[0] != before[0], "the folder it was in wasn't told");
        assert!(after[1] != before[1], "the explorer showing it wasn't told");
        assert!(after[2] != before[2], "an explorer showing a folder inside it wasn't told");
        told = true;
        break;
    }
    assert!(told, "an unrelated folder was told every time");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Files changing elsewhere while a big folder is read don't start its read over (it would
/// never finish under a steady stream of changes): it lands, then is read once more.
#[test]
fn changes_during_a_read_wait_for_it_to_land() {
    let dir = fixture("busy");
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    files_changed();
    b.refresh_if_stale();
    assert!(b.listing.running());
    let started = b.reads_started;
    for _ in 0..5 {
        files_changed();
        b.refresh_if_stale();
    }
    // Still the same read (unless it already landed and one more began).
    assert!(b.reads_started <= started + 1, "a running read was started over");
    let deadline = Instant::now() + Duration::from_secs(10);
    while b.listing.running() || generation(&b.dir) != b.seen_generation {
        assert!(Instant::now() < deadline, "the changes were never read");
        std::thread::sleep(Duration::from_millis(1));
        b.refresh_if_stale();
    }
    assert!(b.reads_started > started, "what changed during the read wasn't read after it");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A file operation makes only the explorers showing its folders re-read; `files_changed`
/// (nobody knows where) makes them all.
#[test]
fn operations_reread_only_their_folders() {
    let dir = fixture("per-folder");
    let (mut a, mut b) = (FileExplorer::new(dir.join("beta")), FileExplorer::new(dir.join("Alpha")));
    // Other tests call `files_changed` (every explorer re-reads then): when one does in
    // between, look again.
    let mut only_a = false;
    for _ in 0..10 {
        a.seen_generation = generation(&a.dir);
        b.seen_generation = generation(&b.dir);
        files_changed_in(&[dir.join("beta")]);
        a.refresh_if_stale();
        b.refresh_if_stale();
        assert!(a.listing.running(), "the changed folder wasn't re-read");
        only_a = !b.listing.running();
        settle(&mut a);
        settle(&mut b);
        if only_a {
            break;
        }
    }
    assert!(only_a, "another folder was re-read");

    files_changed();
    a.refresh_if_stale();
    b.refresh_if_stale();
    assert!(a.listing.running() && b.listing.running());
    settle(&mut a);
    settle(&mut b);
    std::fs::remove_dir_all(dir).unwrap();
}
