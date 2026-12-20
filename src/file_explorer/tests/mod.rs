//! Explorer tests: the shared folder fixture and unit tests of the pane state (here), and UI
//! tests that drive a pane through egui (`ui.rs`).

mod ui;

use super::*;
use std::time::Duration;

pub(super) fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nex-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("beta")).unwrap();
    std::fs::create_dir_all(dir.join("Alpha")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden_dir")).unwrap();
    std::fs::write(dir.join("zeta.txt"), "z").unwrap();
    std::fs::write(dir.join("Apple.md"), "apple").unwrap();
    std::fs::write(dir.join(".env"), "x").unwrap();
    dir
}

fn names(b: &FileExplorer) -> Vec<&str> {
    b.entries.iter().map(|e| e.name.as_str()).collect()
}

#[test]
fn folders_first_then_case_insensitive() {
    let dir = fixture("sort");
    let b = FileExplorer::new(dir.clone());
    assert_eq!(names(&b), ["Alpha", "beta", "Apple.md", "zeta.txt"]);
    assert_eq!(b.entries[2].size, Some(5));
    assert_eq!(b.entries[0].size, None);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn hidden_files_toggle() {
    let dir = fixture("hidden");
    let mut b = FileExplorer::new(dir.clone());
    assert!(!names(&b).iter().any(|n| n.starts_with('.')));
    b.toggle_hidden();
    assert_eq!(names(&b), [".hidden_dir", "Alpha", "beta", ".env", "Apple.md", "zeta.txt"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reveal_item_selects_it_showing_hidden_files_if_needed() {
    let dir = fixture("reveal");
    let mut b = FileExplorer::new(dir.clone());
    b.reveal_item(&dir.join("zeta.txt"));
    assert_eq!(b.entries[b.selected].name, "zeta.txt");
    assert!(!b.show_hidden);
    b.reveal_item(&dir.join(".env"));
    assert!(b.show_hidden);
    assert_eq!(b.entries[b.selected].name, ".env");
    // Items outside this folder are left alone.
    b.reveal_item(&dir.join("beta/nothing"));
    assert_eq!(b.entries[b.selected].name, ".env");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn up_selects_the_folder_we_came_from() {
    let dir = fixture("up");
    let mut b = FileExplorer::new(dir.join("beta"));
    b.up();
    assert_eq!(b.dir, dir);
    assert_eq!(b.entries[b.selected].name, "beta");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn back_and_forward() {
    let dir = fixture("history");
    std::fs::create_dir(dir.join("beta/deep")).unwrap();
    let mut b = FileExplorer::new(dir.clone());
    assert!(!b.can_go_back());
    b.navigate(dir.join("beta"));
    b.navigate(dir.join("beta/deep"));
    b.go_back();
    assert_eq!(b.dir, dir.join("beta"));
    assert_eq!(b.entries[b.selected].name, "deep");
    b.go_back();
    assert_eq!(b.dir, dir);
    assert_eq!(b.entries[b.selected].name, "beta");
    assert!(!b.can_go_back());
    b.go_forward();
    assert_eq!(b.dir, dir.join("beta"));
    // Going somewhere new forgets the folders ahead.
    b.navigate(dir.join("Alpha"));
    assert!(!b.can_go_forward());
    b.go_back();
    assert_eq!(b.dir, dir.join("beta"));
    // Up counts as a step too.
    b.up();
    b.go_back();
    assert_eq!(b.dir, dir.join("beta"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unreadable_dir_reports_error() {
    let b = FileExplorer::new(PathBuf::from("/definitely/not/a/real/dir"));
    assert!(b.error.is_some());
    assert!(b.entries.is_empty());
}

#[test]
fn targets_follow_marks_in_listing_order() {
    let dir = fixture("targets");
    let mut b = FileExplorer::new(dir.clone());
    assert_eq!(b.targets(), [dir.join("Alpha")]);
    b.toggle_mark(3);
    b.toggle_mark(1);
    assert_eq!(b.targets(), [dir.join("beta"), dir.join("zeta.txt")]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Wait for the listing being read in the background, as a paint would take it.
fn settle(b: &mut FileExplorer) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while b.listing.running() {
        assert!(Instant::now() < deadline, "the listing never arrived");
        std::thread::sleep(Duration::from_millis(1));
        b.poll_listing();
    }
}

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

/// Whether the delete dialog warns about folders is worked out once, when it is asked for,
/// from the listing: the dialog doesn't look at the disk on every frame it is open.
#[test]
fn delete_dialog_knows_about_folders_from_the_listing() {
    let dir = fixture("delete-folder");
    let mut b = FileExplorer::new(dir.clone());
    b.selected = 3;
    b.request_delete();
    assert_eq!(b.confirm_delete.as_deref(), Some(&[dir.join("zeta.txt")][..]));
    assert!(!b.delete_has_folder);
    b.cancel_delete();

    b.toggle_mark(3);
    b.toggle_mark(0);
    b.request_delete();
    assert!(b.delete_has_folder);
    // The answer was taken when asked: the folder vanishing from the disk doesn't change it.
    std::fs::remove_dir_all(dir.join("Alpha")).unwrap();
    assert!(b.delete_has_folder);
    b.cancel_delete();

    // A link to a folder is deleted as a link, without what's inside the folder.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("beta"), dir.join("link")).unwrap();
        b.clear_selection();
        b.refresh();
        let link = b.entries.iter().position(|e| e.name == "link").unwrap();
        assert!(b.entries[link].is_dir && b.entries[link].is_symlink);
        b.selected = link;
        b.request_delete();
        assert!(!b.delete_has_folder);
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn local_explorers_share_an_origin() {
    let dir = fixture("origin");
    let (a, b) = (FileExplorer::new(dir.clone()), FileExplorer::new(dir.join("beta")));
    assert_eq!(a.origin(), b.origin());
    assert!(!a.origin().is_remote());
    std::fs::remove_dir_all(dir).unwrap();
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

/// A re-read that comes in late keeps the item selected (by name), the scroll position and
/// the rename in progress, though the order shifted under them.
#[test]
fn late_listing_keeps_selection_scroll_and_rename() {
    let dir = fixture("late");
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    b.selected = 3;
    b.start_rename();
    b.scroll.set(17.0);
    std::fs::create_dir(dir.join("Aardvark")).unwrap();

    files_changed();
    b.refresh_if_stale();
    assert!(b.listing.running());
    settle(&mut b);
    assert_eq!(names(&b), ["Aardvark", "Alpha", "beta", "Apple.md", "zeta.txt"]);
    assert_eq!(b.entries[b.selected].name, "zeta.txt");
    assert_eq!(b.rename.as_ref().map(|r| r.path.clone()), Some(dir.join("zeta.txt")));
    assert_eq!(b.scroll.pos, 17.0);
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

/// A new item and a renamed one are selected (and a new one named) once the listing is in,
/// however late it comes.
#[test]
fn rename_and_create_select_after_a_late_listing() {
    let dir = fixture("late-create");
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    b.create_item(true);
    settle(&mut b);
    let made = b.rename.as_ref().map(|r| r.path.clone()).expect("the new folder isn't being named");
    assert_eq!(b.entries[b.selected].path, made);
    assert!(made.is_dir());

    b.rename.as_mut().unwrap().field.text = "Zulu".into();
    b.commit_rename();
    settle(&mut b);
    assert_eq!(b.entries[b.selected].name, "Zulu");
    assert!(b.rename.is_none());
    std::fs::remove_dir_all(dir).unwrap();
}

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

/// Up or Back into a folder whose listing comes in late still scrolls to the folder we came
/// from: a paint while the folder was empty had nothing to scroll to and used up the request.
#[test]
fn late_listing_scrolls_to_where_we_came_from() {
    let dir = fixture("late-reveal");
    let mut b = FileExplorer::new(dir.join("beta"));
    b.sync_budget = Duration::ZERO;
    b.up();
    assert!(b.entries.is_empty());
    // What `update_scroll` does on a paint while the listing is empty.
    b.reveal = false;
    settle(&mut b);
    assert_eq!(b.entries[b.selected].name, "beta");
    assert!(b.reveal, "the folder we came from isn't scrolled into view");
    std::fs::remove_dir_all(dir).unwrap();
}

/// What waits to be selected (an item made or renamed on an ssh host, once its job is done)
/// isn't taken by a read that was already on its way: that read is started over.
#[test]
fn a_pending_selection_waits_for_a_fresh_read() {
    let dir = fixture("pending-after");
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    files_changed();
    b.refresh_if_stale();
    assert!(b.listing.running());
    let started = b.reads_started;
    // The job made the item, then says to select it (as `poll_jobs` does).
    std::fs::write(dir.join("made.txt"), "m").unwrap();
    b.after_listing(After::Select(dir.join("made.txt")));
    files_changed_in(std::slice::from_ref(&dir));
    b.refresh_in_background();
    assert_eq!(b.reads_started, started + 1, "the read on its way kept going");
    settle(&mut b);
    assert_eq!(b.entries[b.selected].name, "made.txt");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Up into a folder read slowly, with files changing elsewhere all the while: the read isn't
/// started over by every change (the folder we came from waits for it), so it lands and the
/// folder we came from is selected.
#[test]
fn navigating_under_a_stream_of_changes_still_lands() {
    let dir = fixture("busy-up");
    let mut b = FileExplorer::new(dir.join("beta"));
    b.sync_budget = Duration::ZERO;
    b.up();
    assert!(b.listing.running());
    let started = b.reads_started;
    let deadline = Instant::now() + Duration::from_secs(10);
    while b.entries.is_empty() {
        assert!(Instant::now() < deadline, "the folder was never listed");
        files_changed();
        b.refresh_if_stale();
        // Once it has landed, one more read of what changed meanwhile is right.
        if b.entries.is_empty() {
            assert_eq!(b.reads_started, started, "a change started the read over");
        }
        std::thread::sleep(Duration::from_micros(200));
    }
    assert_eq!(b.entries[b.selected].name, "beta");
    assert!(b.reveal);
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

/// A new item in a folder still being read is named at once: what is typed right after goes
/// into its name, not to type-to-find, and it is selected once the listing is in.
#[test]
fn new_item_in_a_slow_folder_is_named_at_once() {
    let dir = fixture("slow-create");
    let mut b = FileExplorer::new(dir.clone());
    b.sync_budget = Duration::ZERO;
    b.create_item(false);
    let made = b.rename.as_ref().map(|r| r.path.clone()).expect("the name field didn't open at once");
    assert!(b.editing());
    assert!(b.text("notes.txt"));
    assert!(b.find.is_none());
    settle(&mut b);
    assert_eq!(b.entries[b.selected].path, made);
    let r = b.rename.as_ref().expect("the name field closed when the listing came in");
    assert_eq!(r.field.text, "notes.txt");
    b.commit_rename();
    settle(&mut b);
    assert_eq!(b.entries[b.selected].name, "notes.txt");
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
