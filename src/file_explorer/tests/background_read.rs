//! Reading a folder off the UI thread: re-reads of a stale listing, the wait on opening, reads
//! that are superseded, and "Loading…".

use super::*;

/// A stale listing on this machine is re-read on another thread: `refresh_if_stale` returns
/// with the listing, selection, marks and scroll position as they were (and no "Loading…"),
/// and the new listing replaces it once it is in, the same items still selected.
#[test]
fn stale_listing_is_reread_in_the_background() {
    let dir = fixture("background");
    let mut b = FileExplorer::new(dir.clone());
    b.selected = 3;
    b.toggle_mark(1);
    b.selected = 3;
    b.scroll.set(17.0);
    std::fs::write(dir.join("Banana.md"), "b").unwrap();
    std::fs::remove_file(dir.join("Apple.md")).unwrap();

    files_changed();
    b.refresh_if_stale();
    assert!(b.listing.running(), "nothing is being read");
    assert!(!b.loading());
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "zeta.txt"]);
    assert_eq!((b.selected, b.scroll.pos), (3, 17.0));

    settle(&mut b);
    assert_eq!(names(&b), ["Alpha", "beta", "Banana.md", "zeta.txt"]);
    assert_eq!(b.entries[b.selected].name, "zeta.txt");
    assert_eq!(b.marked, BTreeSet::from([dir.join("beta")]));
    assert_eq!(b.scroll.pos, 17.0);
    assert_eq!(b.error, None);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A listing not read for a while (and not watched) is re-read the same way.
#[test]
fn old_listing_is_reread_in_the_background() {
    let dir = fixture("old");
    let mut b = FileExplorer::new(dir.clone());
    std::fs::write(dir.join("Banana.md"), "b").unwrap();
    // Not watched (as on an ssh host or another OS): only the timer says it is stale.
    b.watch = None;
    b.last_refresh = Instant::now() - b.backend.machine().refresh_interval();
    b.refresh_if_stale();
    assert!(b.listing.running(), "nothing is being read");
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "zeta.txt"]);
    settle(&mut b);
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "Banana.md", "zeta.txt"]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Opening another folder forgets a background read of the one left: its answer never
/// replaces the new folder's listing.
#[test]
fn navigating_forgets_the_read_on_its_way() {
    let dir = fixture("forget");
    std::fs::write(dir.join("beta/inside.txt"), "x").unwrap();
    let mut b = FileExplorer::new(dir.clone());
    files_changed();
    b.refresh_if_stale();
    assert!(b.listing.running());
    b.navigate(dir.join("beta"));
    assert!(!b.listing.running());
    std::thread::sleep(Duration::from_millis(20));
    b.poll_listing();
    assert_eq!(names(&b), ["inside.txt"]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A folder that goes away while shown says so once the background read finds out.
#[test]
fn background_read_reports_a_missing_folder() {
    let dir = fixture("gone");
    let mut b = FileExplorer::new(dir.clone());
    std::fs::remove_dir_all(&dir).unwrap();
    files_changed();
    b.refresh_if_stale();
    settle(&mut b);
    assert!(b.error.is_some());
    assert!(b.entries.is_empty());
}

/// Opening a folder doesn't wait for a read that is slow: the folder shows empty (and says
/// so once it has been a moment), and the listing comes in later with what to select.
#[test]
fn opening_a_big_folder_returns_before_its_listing() {
    let dir = fixture("big-open");
    let mut b = FileExplorer::new(dir.join("beta"));
    b.sync_budget = Duration::ZERO;
    b.up();
    assert!(b.listing.running());
    assert!(b.entries.is_empty());
    assert!(b.loading());
    assert!(b.loading_text_in().is_some());
    settle(&mut b);
    assert_eq!(b.dir, dir);
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "zeta.txt"]);
    // The folder we came from is selected, though the listing came in late.
    assert_eq!(b.entries[b.selected].name, "beta");
    assert!(!b.loading());
    std::fs::remove_dir_all(dir).unwrap();
}

/// A small folder is listed within the wait, as if it had been read right away.
#[test]
fn small_folders_list_within_the_budget() {
    let dir = fixture("small-open");
    let mut b = FileExplorer::new(dir.clone());
    b.navigate(dir.join("beta"));
    assert!(!b.listing.running());
    assert!(!b.loading());
    b.up();
    assert!(!b.listing.running());
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "zeta.txt"]);
    assert_eq!(b.entries[b.selected].name, "beta");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Opening one folder and then another at once: only the second one's listing is shown.
#[test]
fn superseded_listing_is_dropped() {
    let dir = fixture("superseded");
    std::fs::write(dir.join("beta/in-beta.txt"), "x").unwrap();
    std::fs::write(dir.join("Alpha/in-alpha.txt"), "x").unwrap();
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    b.navigate(dir.join("beta"));
    b.navigate(dir.join("Alpha"));
    settle(&mut b);
    std::thread::sleep(Duration::from_millis(50));
    b.poll_listing();
    assert_eq!(b.dir, dir.join("Alpha"));
    assert_eq!(names(&b), ["in-alpha.txt"]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Opening a folder forgets the error of the one left: it doesn't show while a big folder is read.
#[test]
fn opening_a_folder_forgets_the_last_error() {
    let dir = fixture("error-gone");
    let mut b = FileExplorer::new(dir.join("missing"));
    assert!(b.error.is_some());
    b.sync_budget = Duration::ZERO;
    b.navigate(dir.clone());
    assert_eq!(b.error, None);
    settle(&mut b);
    assert_eq!(b.error, None);
    std::fs::remove_dir_all(dir).unwrap();
}

/// "Loading…" waits for `LOADING_DELAY`, and the pane asks to be painted when it is due.
#[test]
fn quiet_loading_text_until_due() {
    let dir = fixture("quiet");
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    b.navigate(dir.join("beta"));
    assert!(b.loading());
    assert!(b.loading_text_in().is_some_and(|d| d <= LOADING_DELAY));
    b.awaiting = Some(Instant::now() - Duration::from_millis(200));
    assert!(b.loading());
    assert_eq!(b.loading_text_in(), None);
    settle(&mut b);
    assert!(!b.loading());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Measures opening a big folder: `cargo test --release --locked -p nex --lib -- --ignored measure_listing --nocapture`.
#[test]
#[ignore = "a measurement, not a check"]
fn measure_listing_a_big_folder() {
    let dir = fixture("measure");
    let big = dir.join("big");
    std::fs::create_dir_all(&big).unwrap();
    for i in 0..20_000 {
        std::fs::write(big.join(format!("file-{i:05}.txt")), "x").unwrap();
    }
    let best = (0..5)
        .map(|_| {
            let t = Instant::now();
            let n = fs::ops::read_entries(&big, false).unwrap().len();
            assert_eq!(n, 20_000);
            t.elapsed()
        })
        .min()
        .unwrap();
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = SYNC_LISTING;
    let t = Instant::now();
    b.navigate(big);
    let held = t.elapsed();
    settle(&mut b);
    println!("read_entries of 20000 files, best of 5: {best:?}");
    println!("navigate held the caller for: {held:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
