//! A listing that comes in late: the selection, scroll position, rename and what waits to be
//! selected.

use super::*;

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
