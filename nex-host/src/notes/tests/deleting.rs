//! Tests of deleting notes, and of following one that was renamed.

use super::*;

#[test]
fn a_note_nothing_recorded_is_not_followed_after_a_rename() {
    let dir = tmp("notes-moved-unrecorded");
    std::fs::create_dir_all(notes_dir(&dir)).unwrap();
    std::fs::write(notes_dir(&dir).join("ideas.md"), "# Ideas\n").unwrap();
    let seen = list(&dir).unwrap().remove(0);
    assert_eq!(seen.started_by, None);
    // An agent retitles it: the file is renamed, and the index records it for the first time.
    save(&dir, "ideas.md", "# Better ideas\n", &agent(), now_ms()).unwrap();
    // Its `started_at` is only its file's time, which another unindexed note can share:
    // never followed.
    assert!(find_moved(&dir, &seen).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_note_removes_its_file_and_entry() {
    let dir = tmp("notes-delete");
    let gone = create(&dir, "Gone", "", &agent(), now_ms()).unwrap();
    let kept = create(&dir, "Kept", "", &agent(), now_ms()).unwrap();
    delete(&dir, &gone.file).unwrap();
    assert!(!notes_dir(&dir).join(&gone.file).exists());
    assert!(!load_index(&dir).notes.contains_key(&gone.file));
    let listed = list(&dir).unwrap();
    assert_eq!(listed.iter().map(|n| n.file.as_str()).collect::<Vec<_>>(), [kept.file.as_str()]);
    assert!(load_index(&dir).notes.contains_key(&kept.file));
    assert_eq!(delete(&dir, &gone.file).unwrap_err().kind(), io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_missing_file_drops_its_stale_entry() {
    let dir = tmp("notes-delete-stale");
    let note = create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
    std::fs::remove_file(notes_dir(&dir).join(&note.file)).unwrap();
    assert!(load_index(&dir).notes.contains_key(&note.file));
    assert_eq!(delete(&dir, &note.file).unwrap_err().kind(), io::ErrorKind::NotFound);
    assert!(!load_index(&dir).notes.contains_key(&note.file));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_removal_keeps_the_index_entry() {
    let dir = tmp("notes-delete-fails");
    let note = create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
    // Something `remove_file` can't remove, and isn't `NotFound`: a folder of that name.
    let path = notes_dir(&dir).join(&note.file);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let err = delete(&dir, &note.file).unwrap_err();
    assert_ne!(err.kind(), io::ErrorKind::NotFound);
    assert!(load_index(&dir).notes.contains_key(&note.file), "the entry stays while the note might");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_name_with_a_folder_is_refused() {
    let dir = tmp("notes-delete-bad");
    create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
    assert_eq!(delete(&dir, "../x.md").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    assert_eq!(md_count(&dir), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finding_a_renamed_note() {
    let dir = tmp("notes-moved");
    let t = now_ms();
    let old = create(&dir, "Plan", "", &Author::You, t).unwrap();
    save(&dir, "plan.md", "# Better plan\n", &agent(), t + 1).unwrap();
    assert_eq!(find_moved(&dir, &old).unwrap().unwrap().file, "better-plan.md");
    std::fs::remove_file(notes_dir(&dir).join("better-plan.md")).unwrap();
    assert!(find_moved(&dir, &old).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn find_moved_never_follows_an_unindexed_note() {
    let dir = tmp("notes-moved-unindexed");
    let folder = notes_dir(&dir);
    std::fs::create_dir_all(&folder).unwrap();
    let when = std::time::SystemTime::now() - std::time::Duration::from_secs(100);
    for name in ["a.md", "b.md"] {
        let mut f = std::fs::File::create(folder.join(name)).unwrap();
        f.write_all(format!("# {name}\n").as_bytes()).unwrap();
        f.set_modified(when).unwrap();
    }
    let listed = list(&dir).unwrap();
    let old = listed.iter().find(|n| n.file == "a.md").unwrap().clone();
    assert_eq!(old.started_by, None);
    std::fs::remove_file(folder.join("a.md")).unwrap();
    assert!(find_moved(&dir, &old).unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The delete waits for the folder's lock before it looks: a writer holding it renames
/// the note and gives its name to another, and the one asked for is deleted, not that.
/// Unix only: the lock is a no-op elsewhere.
#[test]
#[cfg(unix)]
fn a_delete_checks_the_note_under_the_lock() {
    let dir = tmp("notes-delete-if-locked");
    let made = create(&dir, "Plan", "old\n", &Author::You, 1_000).unwrap();
    let which = Identity::of(&made);
    let held = lock(&dir).unwrap();
    let at = (dir.clone(), made.file.clone());
    let delete = std::thread::spawn(move || delete_if(&at.0, &at.1, &which));
    std::thread::sleep(std::time::Duration::from_millis(200));
    let folder = notes_dir(&dir);
    std::fs::rename(folder.join(&made.file), folder.join("better.md")).unwrap();
    std::fs::write(folder.join(&made.file), "# Plan\nnew\n").unwrap();
    let mut index = load_index(&dir);
    let entry = index.notes.remove(&made.file).unwrap();
    index.notes.insert("better.md".into(), entry);
    store_index(&dir, &mut index).unwrap();
    drop(held);
    assert_eq!(delete.join().unwrap().unwrap(), "better.md");
    assert!(std::fs::read_to_string(folder.join(&made.file)).unwrap().contains("new"));
    assert!(!folder.join("better.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_delete_of_an_unrecorded_note_that_changed_says_so_and_keeps_it() {
    let dir = tmp("notes-delete-if-changed");
    let folder = notes_dir(&dir);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("hand.md"), "# Hand\n").unwrap();
    let listed = list(&dir).unwrap();
    let which = Identity { started_at: listed[0].started_at - 5_000, started_by: None };
    let e = delete_if(&dir, "hand.md", &which).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::Other);
    assert!(e.to_string().contains("changed since you asked"), "{e}");
    assert!(folder.join("hand.md").exists());
    assert_eq!(delete_if(&dir, "hand.md", &Identity::of(&listed[0])).unwrap(), "hand.md");
    assert_eq!(delete_if(&dir, "hand.md", &which).unwrap_err().kind(), io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&dir);
}
