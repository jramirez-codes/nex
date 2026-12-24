//! Tests of the notes library.

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use super::*;

fn note(file: &str, edited_at: u64) -> Note {
    Note {
        file: file.into(),
        title: file.into(),
        started_by: None,
        started_at: 0,
        edited_by: None,
        edited_at,
        checked: 0,
        boxes: 0,
        fresh: Vec::new(),
    }
}

#[test]
fn an_unknown_folder_has_no_notes() {
    let library = Library::new();
    assert!(library.notes(&Folder::local(PathBuf::from("/tmp/nowhere"))).is_some_and(<[Note]>::is_empty));
    assert_eq!(library.generation(), 0);
}

#[test]
fn set_sorts_the_latest_first_and_bumps_the_generation_on_change() {
    let mut library = Library::new();
    let dir = Folder::local(PathBuf::from("/tmp/demo"));
    library.set(dir.clone(), vec![note("a.md", 1), note("b.md", 5), note("c.md", 3)]);
    let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
    assert_eq!(files, ["b.md", "c.md", "a.md"]);
    assert_eq!(library.generation(), 1);
    // The same notes again change nothing.
    library.set(dir.clone(), vec![note("c.md", 3), note("a.md", 1), note("b.md", 5)]);
    assert_eq!(library.generation(), 1);
}

#[test]
fn put_replaces_a_renamed_note() {
    let mut library = Library::new();
    let dir = Folder::local(PathBuf::from("/tmp/demo"));
    library.set(dir.clone(), vec![note("untitled.md", 1), note("other.md", 2)]);
    library.put(&dir, "untitled.md", note("plan.md", 9));
    let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
    assert_eq!(files, ["plan.md", "other.md"]);
    assert_eq!(library.generation(), 2);
}

#[test]
fn remove_drops_the_entry_at_once_and_only_when_listed() {
    let mut library = Library::new();
    let dir = Folder::local(PathBuf::from("/tmp/demo"));
    library.set(dir.clone(), vec![note("a.md", 1), note("b.md", 2)]);
    let before = library.generation();
    library.remove(&dir, "a.md");
    let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
    assert_eq!(files, ["b.md"]);
    assert_eq!(library.generation(), before + 1);
    // A folder not listed (a host's) has nothing to take it out of.
    let far = remote("example-host", "/home/user/project");
    library.remove(&far, "a.md");
    assert!(library.notes(&far).is_none());
}

#[test]
fn a_listing_that_began_before_a_remove_doesnt_bring_the_note_back() {
    let path = std::env::temp_dir().join(format!("nex-library-remove-{}", std::process::id()));
    let notes_dir = nex_host::notes::notes_dir(&path);
    let dir = Folder::local(path.clone());
    std::fs::create_dir_all(&notes_dir).unwrap();
    std::fs::write(notes_dir.join("untitled.md"), "# Untitled\n").unwrap();
    let ctx = egui::Context::default();
    let mut library = Library::new();
    library.watch(&ctx, vec![dir.clone()]);
    // The note is deleted while that listing (which found it) runs.
    library.remove(&dir, "untitled.md");
    for _ in 0..200 {
        if library.listing.thread_ended() && !library.listing.running() {
            break;
        }
        library.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    library.poll();
    assert!(library.notes(&dir).unwrap_or_default().is_empty());
    let _ = std::fs::remove_dir_all(&path);
}

#[test]
fn a_dropped_folder_loses_its_notes() {
    let mut library = Library::new();
    let (keep, drop) = (Folder::local(PathBuf::from("/tmp/keep")), Folder::local(PathBuf::from("/tmp/drop")));
    library.set(keep.clone(), vec![note("a.md", 1)]);
    library.set(drop.clone(), vec![note("b.md", 1)]);
    let before = library.generation();
    library.watch(&egui::Context::default(), vec![keep.clone()]);
    assert!(library.notes(&drop).unwrap_or_default().is_empty());
    assert_eq!(library.notes(&keep).unwrap_or_default().len(), 1);
    assert_eq!(library.generation(), before + 1);
}

#[test]
fn watching_lists_a_folder_in_the_background() {
    let ctx = egui::Context::default();
    let path = std::env::temp_dir().join(format!("nex-library-{}", std::process::id()));
    std::fs::create_dir_all(&path).expect("a temp folder");
    let dir = Folder::local(path.clone());
    let mut library = Library::new();
    library.watch(&ctx, vec![dir.clone()]);
    assert!(library.listing.running());
    for _ in 0..500 {
        library.poll();
        if !library.listing.running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!library.listing.running());
    assert!(library.watched.contains_key(&dir));
    // Just listed: another watch starts nothing.
    library.watch(&ctx, vec![dir.clone()]);
    assert!(!library.listing.running());
    let _ = std::fs::remove_dir_all(&path);
}

#[test]
fn a_listing_that_began_before_a_put_doesnt_undo_it() {
    let path = std::env::temp_dir().join(format!("nex-library-put-{}", std::process::id()));
    let notes_dir = nex_host::notes::notes_dir(&path);
    let dir = Folder::local(path.clone());
    std::fs::create_dir_all(&notes_dir).unwrap();
    std::fs::write(notes_dir.join("untitled.md"), "# Untitled\n").unwrap();
    let ctx = egui::Context::default();
    let mut library = Library::new();
    library.watch(&ctx, vec![dir.clone()]);
    // A save renames the note while that listing (of the old name) runs.
    library.put(&dir, "untitled.md", note("plan.md", 9));
    for _ in 0..200 {
        if library.listing.thread_ended() && !library.listing.running() {
            break;
        }
        library.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    library.poll();
    let files: Vec<_> = library.notes(&dir).unwrap_or_default().iter().map(|n| n.file.as_str()).collect();
    assert_eq!(files, ["plan.md"]);
    let _ = std::fs::remove_dir_all(&path);
}

fn host(name: &str) -> Host {
    Host::ssh(crate::remote::SshTarget { opts: vec![], destination: name.into() })
}

fn remote(name: &str, dir: &str) -> Folder {
    Folder::remote(host(name), PathBuf::from(dir))
}

fn failed(kind: io::ErrorKind) -> io::Result<Vec<Note>> {
    Err(io::Error::new(kind, "nope"))
}

#[test]
fn the_same_dir_on_two_hosts_and_here_are_three_folders() {
    let mut library = Library::new();
    let (a, b, here) = (remote("example-host", "/home/user/p"), remote("devbox", "/home/user/p"), Folder::local(PathBuf::from("/home/user/p")));
    library.take(
        vec![(a.clone(), Ok(vec![note("a.md", 1)])), (b.clone(), Ok(vec![note("b.md", 1), note("c.md", 2)])), (here.clone(), Ok(vec![]))],
        None,
        Instant::now(),
    );
    // `take` only keeps folders being watched.
    assert!(library.notes(&a).is_none_or(<[Note]>::is_empty));
    library.requested = vec![a.clone(), b.clone(), here.clone()];
    library.take(
        vec![(a.clone(), Ok(vec![note("a.md", 1)])), (b.clone(), Ok(vec![note("b.md", 1), note("c.md", 2)])), (here.clone(), Ok(vec![]))],
        None,
        Instant::now(),
    );
    assert_eq!(library.notes(&a).map(<[Note]>::len), Some(1));
    assert_eq!(library.notes(&b).map(<[Note]>::len), Some(2));
    assert_eq!(library.notes(&here).map(<[Note]>::len), Some(0));
}

#[test]
fn a_remote_folder_has_no_notes_until_listed() {
    let mut library = Library::new();
    let folder = remote("example-host", "/home/user/p");
    library.requested = vec![folder.clone()];
    assert!(library.notes(&folder).is_none());
    library.take(vec![(folder.clone(), Ok(vec![]))], None, Instant::now());
    assert_eq!(library.notes(&folder), Some(&[][..]));
}

#[test]
fn a_host_too_old_for_notes_shows_none_and_is_left_alone_for_a_while() {
    let mut library = Library::new();
    let (old, fine) = (remote("example-host", "/home/user/p"), remote("devbox", "/home/user/p"));
    library.requested = vec![old.clone(), fine.clone()];
    let t0 = Instant::now();
    library.take(vec![(old.clone(), Ok(vec![note("a.md", 1)])), (fine.clone(), Ok(vec![note("b.md", 1)]))], None, t0);
    let before = library.generation();
    let t1 = t0 + Duration::from_secs(10);
    assert!(library.take(vec![(old.clone(), failed(io::ErrorKind::InvalidInput)), (fine.clone(), Ok(vec![note("b.md", 1)]))], None, t1));
    assert_eq!(library.generation(), before + 1);
    assert!(library.notes(&old).is_none());
    assert_eq!(library.notes(&fine).map(<[Note]>::len), Some(1));
    let dirs = [old.clone(), fine.clone()];
    // The other host is listed on schedule; the old one not for a minute.
    assert_eq!(library.due(&dirs, t1 + Duration::from_secs(10)), vec![fine.clone()]);
    assert_eq!(library.due(&dirs, t1 + Duration::from_secs(59)), vec![fine.clone()]);
    assert_eq!(library.due(&dirs, t1 + Duration::from_secs(60)), vec![old.clone(), fine.clone()]);
    // Updated meanwhile: a listing that works clears the mark.
    library.take(vec![(old.clone(), Ok(vec![]))], None, t1 + Duration::from_secs(61));
    assert_eq!(library.notes(&old), Some(&[][..]));
}

#[test]
fn a_host_never_shown_notes_for_bumps_nothing_when_found_old() {
    let mut library = Library::new();
    let folder = remote("example-host", "/home/user/p");
    library.requested = vec![folder.clone()];
    library.take(vec![(folder.clone(), failed(io::ErrorKind::InvalidInput))], None, Instant::now());
    assert_eq!(library.generation(), 0);
    assert!(library.notes(&folder).is_none());
}

#[test]
fn a_lost_connection_keeps_the_notes_shown() {
    let mut library = Library::new();
    let folder = remote("example-host", "/home/user/p");
    library.requested = vec![folder.clone()];
    library.take(vec![(folder.clone(), Ok(vec![note("a.md", 1)]))], None, Instant::now());
    let before = library.generation();
    assert!(!library.take(vec![(folder.clone(), failed(io::ErrorKind::NotConnected))], None, Instant::now()));
    assert_eq!(library.generation(), before);
    assert_eq!(library.notes(&folder).map(<[Note]>::len), Some(1));
}

#[test]
fn remote_folders_are_listed_again_after_ten_seconds_and_local_after_three() {
    let mut library = Library::new();
    let (far, here) = (remote("example-host", "/home/user/p"), Folder::local(PathBuf::from("/home/user/p")));
    library.requested = vec![far.clone(), here.clone()];
    let t0 = Instant::now();
    library.take(vec![(far.clone(), Ok(vec![])), (here.clone(), Ok(vec![]))], None, t0);
    let dirs = [far.clone(), here.clone()];
    assert!(library.due(&dirs, t0 + Duration::from_secs(2)).is_empty());
    assert_eq!(library.due(&dirs, t0 + Duration::from_secs(3)), vec![here.clone()]);
    assert_eq!(library.due(&dirs, t0 + Duration::from_secs(9)), vec![here.clone()]);
    assert_eq!(library.due(&dirs, t0 + Duration::from_secs(10)), vec![far, here]);
}

#[test]
fn a_put_into_a_remote_folder_shows_at_once() {
    let mut library = Library::new();
    let folder = remote("example-host", "/home/user/p");
    library.put(&folder, "untitled.md", note("plan.md", 9));
    library.requested = vec![folder.clone()];
    assert_eq!(library.notes(&folder).map(<[Note]>::len), Some(1));
}

#[test]
fn dropping_a_host_forgets_that_it_was_old() {
    let mut library = Library::new();
    let folder = remote("example-host", "/home/user/p");
    library.requested = vec![folder.clone()];
    library.take(vec![(folder, failed(io::ErrorKind::InvalidInput))], None, Instant::now());
    assert_eq!(library.old_hosts.len(), 1);
    library.watch(&egui::Context::default(), vec![Folder::local(PathBuf::from("/tmp/nowhere-nex-test"))]);
    assert!(library.old_hosts.is_empty());
}

/// A job that ends after `ms` with nothing listed, standing for a host whose ssh hangs.
fn slow_job(ctx: &egui::Context, ms: u64) -> Job<Listing> {
    let mut job = Job::new();
    assert!(job.start("slow-host", ctx.clone(), move || {
        std::thread::sleep(Duration::from_millis(ms));
        Listing::new()
    }));
    job
}

#[test]
fn local_folders_are_listed_while_a_host_is_still_answering() {
    let ctx = egui::Context::default();
    let path = std::env::temp_dir().join(format!("nex-library-slow-host-{}", std::process::id()));
    std::fs::create_dir_all(&path).expect("a temp folder");
    let (here, far) = (Folder::local(path.clone()), remote("example-host", "/home/user/p"));
    let mut library = Library::new();
    library.host_listings.insert(host("example-host"), (slow_job(&ctx, 300), Instant::now()));
    library.watch(&ctx, vec![here.clone(), far]);
    assert!(library.listing.running());
    for _ in 0..200 {
        library.poll();
        if library.watched.contains_key(&here) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(library.watched.contains_key(&here));
    assert!(library.host_listings[&host("example-host")].0.running(), "the host job is still going");
    let _ = std::fs::remove_dir_all(&path);
}

#[test]
fn one_slow_host_doesnt_stop_another_from_being_listed() {
    let ctx = egui::Context::default();
    let (slow, other) = (remote("example-host", "/home/user/p"), remote("devbox", "/home/user/p"));
    let mut library = Library::new();
    library.host_listings.insert(host("example-host"), (slow_job(&ctx, 300), Instant::now()));
    library.watch(&ctx, vec![slow.clone(), other.clone()]);
    assert!(library.host_listings[&host("devbox")].0.running());
    // The other host's job is taken (its ssh isn't there: a failed listing counts) while the
    // slow host's is still going.
    for _ in 0..400 {
        library.poll();
        if library.watched.contains_key(&other) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(library.watched.contains_key(&other));
    assert!(library.host_listings[&host("example-host")].0.running(), "the slow host's job is still going");
    assert!(!library.watched.contains_key(&slow));
}

#[test]
fn an_old_host_that_fails_its_recheck_waits_another_minute() {
    let mut library = Library::new();
    let folder = remote("example-host", "/home/user/p");
    library.requested = vec![folder.clone()];
    let dirs = [folder.clone()];
    let t0 = Instant::now();
    library.take(vec![(folder.clone(), failed(io::ErrorKind::InvalidInput))], None, t0);
    assert!(library.due(&dirs, t0 + Duration::from_secs(59)).is_empty());
    // The recheck can't connect: it stays old, and isn't asked again at once.
    library.take(vec![(folder.clone(), failed(io::ErrorKind::NotConnected))], None, t0 + Duration::from_secs(61));
    assert!(library.notes(&folder).is_none());
    assert!(library.due(&dirs, t0 + Duration::from_secs(62)).is_empty());
    assert_eq!(library.due(&dirs, t0 + Duration::from_secs(122)), vec![folder]);
}
