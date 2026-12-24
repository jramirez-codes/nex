//! Tests of the notes store.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use nex_host::proto::{NoteFolder, Response};

use super::*;
use crate::project_notes::store::ask::{STUCK, STUCK_FOR, checked, is_stuck, with_timeout};
use crate::remote::SshTarget;

fn note(file: &str) -> Note {
    Note { file: file.into(), title: file.into(), started_by: None, started_at: 1, edited_by: None, edited_at: 2, checked: 0, boxes: 0 }
}

fn host(name: &str) -> Host {
    Host::ssh(SshTarget { opts: vec![], destination: name.into() })
}

fn hash_of(f: &Folder) -> u64 {
    let mut h = DefaultHasher::new();
    f.hash(&mut h);
    h.finish()
}

#[test]
fn a_request_that_gets_no_answer_in_time_gives_up_and_its_host_waits() {
    let target = SshTarget { opts: vec![], destination: "slow-host.invalid".into() };
    let slow = with_timeout(
        target.clone(),
        || {
            std::thread::sleep(Duration::from_millis(400));
            1
        },
        Duration::from_millis(50),
    );
    assert_eq!(slow, None);
    // Asked nothing more while that call runs: no thread or ssh piles up behind it.
    assert!(is_stuck(&target));
    let e = ask(&Host::ssh(target.clone()), Request::NoteList { dirs: vec![] }).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::TimedOut);
    // Once it ends, the host is asked again.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while is_stuck(&target) && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!is_stuck(&target));
    // Two calls given up on for one host: the first to end takes out only its own entry.
    let twice = SshTarget { opts: vec![], destination: "twice-host.invalid".into() };
    let short = || {
        std::thread::sleep(Duration::from_millis(200));
    };
    let long = || {
        std::thread::sleep(Duration::from_millis(1500));
    };
    assert_eq!(with_timeout(twice.clone(), short, Duration::from_millis(20)), None);
    assert_eq!(with_timeout(twice.clone(), long, Duration::from_millis(20)), None);
    std::thread::sleep(Duration::from_millis(500));
    assert!(is_stuck(&twice), "the longer call still runs");
    // An entry past its time is dropped even if its call never ends.
    let never = SshTarget { opts: vec![], destination: "never-host.invalid".into() };
    STUCK.lock().unwrap().push((u64::MAX, never.clone(), Instant::now() - STUCK_FOR));
    assert!(!is_stuck(&never));
    let fast = SshTarget { opts: vec![], destination: "fast-host.invalid".into() };
    assert_eq!(with_timeout(fast.clone(), || 2, Duration::from_secs(5)), Some(2));
    assert!(!is_stuck(&fast));
}

#[test]
fn a_save_that_was_written_or_found_changed() {
    let written = Response { ok: true, note: Some(note("a.md")), ..Response::default() };
    assert_eq!(saved_of(written).unwrap(), Saved::Written(note("a.md")));
    let changed = Response { ok: true, note: Some(note("a.md")), text: Some("new".into()), changed: true, ..Response::default() };
    assert_eq!(saved_of(changed).unwrap(), Saved::Changed { text: "new".into(), note: note("a.md") });
}

#[test]
fn failed_answers_read_as_their_io_errors() {
    let kind = |text: &str| checked(Response::error(text)).unwrap_err().kind();
    assert_eq!(kind("no such note: a.md"), io::ErrorKind::NotFound);
    assert_eq!(kind("bad request: unknown op"), io::ErrorKind::InvalidInput);
    assert_eq!(kind("disk full"), io::ErrorKind::Other);
    assert_eq!(checked(Response { ok: false, ..Response::default() }).unwrap_err().to_string(), "failed");
    assert!(checked(Response::ok()).is_ok());
}

#[test]
fn a_local_delete_removes_the_file_and_a_missing_one_is_not_found() {
    let dir = std::env::temp_dir().join(format!("nex-store-delete-{}", std::process::id()));
    let folder = Folder::local(dir.clone());
    let made = notes::create(&dir, "Plan", "words\n", &Author::You, now_ms()).unwrap();
    assert!(list(&folder).unwrap().iter().any(|n| n.file == made.file));
    let which = Identity::of(&made);
    assert_eq!(delete(&folder, &made.file, &which).unwrap(), made.file);
    assert!(list(&folder).unwrap().is_empty());
    assert_eq!(delete(&folder, &made.file, &which).unwrap_err().kind(), io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two notes nothing recorded, with equal file times: a host's listing must not take one
/// for the other renamed. Changes `PATH` (a process of its own under nextest).
#[test]
#[cfg(target_os = "linux")]
fn an_unrecorded_note_is_never_followed_on_a_host() {
    use std::os::unix::fs::PermissionsExt;

    let _env = env_lock();
    let root = std::env::temp_dir().join(format!("nex-store-moved-{}", std::process::id()));
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let answer = root.join("answer");
    std::fs::write(bin.join("ssh"), "#!/bin/sh\ncat > /dev/null\ncat \"$FAKE_ANSWER\"\n").unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: under nextest a process of its own; else the other tests that set it wait.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("FAKE_ANSWER", &answer);
    }
    let folders = vec![NoteFolder { dir: "/home/user/project".into(), notes: vec![note("b.md")], error: None }];
    let listing = Response { ok: true, folders: Some(folders), text: Some("# b\n".into()), ..Response::default() };
    std::fs::write(&answer, format!("{}\n", serde_json::to_string(&listing).unwrap())).unwrap();
    let folder = Folder::remote(host("example-host.invalid"), PathBuf::from("/home/user/project"));
    assert!(find_moved(&folder, &note("a.md")).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&root);
}

/// A delete over a stand-in `ssh` that records the request it is sent and answers with
/// what the test says: a `note_delete` goes out, an ok answer is `Ok`, and the `bad request`
/// an older nex-host answers is `InvalidInput`. Changes `PATH` (every test of nextest
/// runs in a process of its own).
#[test]
#[cfg(target_os = "linux")]
fn a_delete_on_a_host_sends_note_delete_and_an_old_host_is_invalid_input() {
    use std::os::unix::fs::PermissionsExt;

    let _env = env_lock();
    let root = std::env::temp_dir().join(format!("nex-store-fake-ssh-{}", std::process::id()));
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let (log, answer) = (root.join("log"), root.join("answer"));
    std::fs::write(bin.join("ssh"), "#!/bin/sh\ncat >> \"$FAKE_LOG\"\ncat \"$FAKE_ANSWER\"\n").unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: under nextest a process of its own; else the other tests that set it wait.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("FAKE_LOG", &log);
        std::env::set_var("FAKE_ANSWER", &answer);
    }
    let folder = Folder::remote(host("example-host.invalid"), PathBuf::from("/home/user/project"));

    std::fs::write(&answer, format!("{}\n", serde_json::to_string(&Response::ok()).unwrap())).unwrap();
    let which = Identity { started_at: 5, started_by: Some(Author::You) };
    assert_eq!(delete(&folder, "plan.md", &which).unwrap(), "plan.md");
    let sent = std::fs::read_to_string(&log).unwrap();
    assert!(
        sent.contains("note_delete") && sent.contains("plan.md") && sent.contains("/home/user/project") && sent.contains("started_at"),
        "sent: {sent}"
    );

    std::fs::write(&answer, format!("{}\n", serde_json::to_string(&Response::error("bad request: unknown op")).unwrap())).unwrap();
    assert_eq!(delete(&folder, "plan.md", &which).unwrap_err().kind(), io::ErrorKind::InvalidInput);

    std::fs::write(&answer, format!("{}\n", serde_json::to_string(&Response::error("no such note: plan.md")).unwrap())).unwrap();
    assert_eq!(delete(&folder, "plan.md", &which).unwrap_err().kind(), io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_listing_maps_back_to_the_folders_asked() {
    let dirs = [PathBuf::from("/home/user/a"), PathBuf::from("/home/user/b"), PathBuf::from("/home/user/c")];
    let folders = vec![
        NoteFolder { dir: "/home/user/a".into(), notes: vec![note("a.md")], error: None },
        NoteFolder { dir: "/home/user/b".into(), notes: vec![], error: Some("permission denied".into()) },
    ];
    let listed = folders_of(&dirs, Response { ok: true, folders: Some(folders), ..Response::default() }).unwrap();
    assert_eq!(listed.iter().map(|(d, _)| d.clone()).collect::<Vec<_>>(), dirs);
    assert_eq!(listed[0].1.as_ref().unwrap(), &vec![note("a.md")]);
    assert_eq!(listed[1].1.as_ref().unwrap_err().to_string(), "permission denied");
    assert!(listed[2].1.is_err());
}

#[test]
fn an_answer_without_folders_is_not_a_notes_answer() {
    let e = folders_of(&[PathBuf::from("/home/user/a")], Response::ok()).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
}

#[test]
fn make_keys_differ() {
    let keys: std::collections::HashSet<String> = (0..1000).map(|_| make_key()).collect();
    assert_eq!(keys.len(), 1000);
}

#[test]
fn a_local_make_with_one_key_is_made_once() {
    let dir = std::env::temp_dir().join(format!("nex-store-key-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a folder");
    let folder = Folder::local(dir.clone());
    let key = make_key();
    let (one, _) = create(&folder, "Untitled", "", &key).expect("made");
    let (again, _) = create(&folder, "Untitled", "", &key).expect("made again");
    assert_eq!(one.file, again.file);
    let (other, _) = create(&folder, "Untitled", "", &make_key()).expect("made another");
    assert_ne!(one.file, other.file);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_made_note_comes_with_its_text() {
    let made = Response { ok: true, note: Some(note("a.md")), text: Some("# A\n".into()), ..Response::default() };
    assert_eq!(made_of(made, Some("sent")).unwrap(), (note("a.md"), "# A\n".to_string()));
    let bare = Response { ok: true, note: Some(note("a.md")), ..Response::default() };
    assert_eq!(made_of(bare, Some("sent")).unwrap().1, "sent");
}

#[test]
fn folders_on_the_same_host_are_equal_however_it_is_reached() {
    let dir = PathBuf::from("/home/user/project");
    let a = Folder::remote(host("example-host"), dir.clone());
    let b = Folder::remote(host("example-host"), dir.clone());
    assert_eq!((&a, hash_of(&a)), (&b, hash_of(&b)));
    assert_ne!(a, Folder::remote(host("devbox"), dir.clone()));
    assert_ne!(a, Folder::local(dir));
}

#[test]
#[cfg(target_os = "linux")]
fn a_move_on_a_host_sends_note_move_and_answers_the_note() {
    use std::os::unix::fs::PermissionsExt;

    let _env = env_lock();
    let root = std::env::temp_dir().join(format!("nex-store-fake-ssh-move-{}", std::process::id()));
    let bin = root.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let (log, answer) = (root.join("log"), root.join("answer"));
    std::fs::write(bin.join("ssh"), "#!/bin/sh\ncat >> \"$FAKE_LOG\"\ncat \"$FAKE_ANSWER\"\n").unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: under nextest a process of its own; else the other tests that set it wait.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("FAKE_LOG", &log);
        std::env::set_var("FAKE_ANSWER", &answer);
    }
    let folder = Folder::remote(host("example-host.invalid"), PathBuf::from("/home/user/project"));

    let moved = note("plans/plan.md");
    let reply = Response { ok: true, note: Some(moved.clone()), ..Response::default() };
    std::fs::write(&answer, format!("{}\n", serde_json::to_string(&reply).unwrap())).unwrap();
    let which = Identity { started_at: 5, started_by: Some(Author::You) };
    assert_eq!(move_to(&folder, "plan.md", &which, "plans").unwrap(), moved);
    let sent = std::fs::read_to_string(&log).unwrap();
    assert!(sent.contains("note_move") && sent.contains("\"folder\":\"plans\""), "sent: {sent}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_read_answers_the_file_asked_for_not_one_of_its_name() {
    let dir = std::env::temp_dir().join(format!("nex-store-read-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // Deeper than the listing goes, so only a look at that very file finds it.
    let file = "a/b/c/d/e/f/g/h/i/alpha.md";
    let path = nex_host::notes::notes_dir(&dir).join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "# Alpha\n").unwrap();
    let (text, note) = read(&Folder::local(dir.clone()), file).unwrap();
    assert_eq!(text, "# Alpha\n");
    assert_eq!(note.map(|n| n.file).as_deref(), Some(file));
    let _ = std::fs::remove_dir_all(&dir);
}
