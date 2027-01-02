//! Changes made to a note's file by anything but nex: when they are marked, and when they can't be.

use super::*;

fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(notes_dir(dir).join(file), text).unwrap();
}

/// The numbers of the lines of note `file` that are marked.
fn marked(dir: &Path, file: &str) -> Vec<usize> {
    read_with_note(dir, file).unwrap().1.unwrap().fresh.iter().map(|f| f.line).collect()
}

fn plan(name: &str) -> std::path::PathBuf {
    let dir = tmp(name);
    create(&dir, "Plan", "mine\n", &Author::You, now_ms()).unwrap();
    dir
}

#[test]
fn an_outside_change_is_marked_once_and_gone_when_read() {
    let dir = plan("outside-once");
    write(&dir, "plan.md", "# Plan\n\nmine\ntheirs\n");
    let first = read_with_note(&dir, "plan.md").unwrap().1.unwrap().fresh;
    let again = read_with_note(&dir, "plan.md").unwrap().1.unwrap().fresh;
    assert_eq!(first.iter().map(|f| f.line).collect::<Vec<_>>(), [3]);
    assert_eq!(first, again, "the same mark, by the same id");
    seen(&dir, &[first[0].id]).unwrap();
    assert!(marked(&dir, "plan.md").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn your_save_over_an_outside_change_leaves_it_marked_and_not_your_line() {
    let dir = plan("outside-save");
    // Nobody read it in between.
    let theirs = "# Plan\n\nmine\ntheirs\n";
    write(&dir, "plan.md", theirs);
    save_over(&dir, "plan.md", theirs, "# Plan\n\nmine\ntheirs\nmine too\n", &Author::You, now_ms()).unwrap();
    assert_eq!(marked(&dir, "plan.md"), [3]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_nothing_recorded_is_marked_from_its_first_read_on() {
    let dir = tmp("outside-by-hand");
    std::fs::create_dir_all(notes_dir(&dir).join("plans")).unwrap();
    write(&dir, "plans/hand.md", "# Hand\none\n");
    let before = list(&dir).unwrap().remove(0);
    assert!(marked(&dir, "plans/hand.md").is_empty(), "nothing to compare it with");
    assert_eq!(list(&dir).unwrap().remove(0), before, "it is listed as before");
    write(&dir, "plans/hand.md", "# Hand\none\ntwo\n");
    assert_eq!(marked(&dir, "plans/hand.md"), [2]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reading_a_note_nothing_recorded_doesnt_let_a_changed_one_be_deleted() {
    let dir = tmp("outside-delete");
    std::fs::create_dir_all(notes_dir(&dir)).unwrap();
    write(&dir, "hand.md", "# Hand\none\n");
    let path = notes_dir(&dir).join("hand.md");
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(an_hour_ago).unwrap();
    let asked = Identity::of(&read_with_note(&dir, "hand.md").unwrap().1.unwrap());
    write(&dir, "hand.md", "# Hand\nchanged\n");
    assert_eq!(marked(&dir, "hand.md"), [1]);
    assert!(delete_if(&dir, "hand.md", &asked).is_err());
    assert!(path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder with the hand-made note `hand.md`, holding `text`, which nex has read.
fn read_by_hand(name: &str, text: &str) -> std::path::PathBuf {
    let dir = tmp(name);
    std::fs::create_dir_all(notes_dir(&dir)).unwrap();
    write(&dir, "hand.md", text);
    assert!(marked(&dir, "hand.md").is_empty());
    dir
}

#[test]
fn reading_a_note_nothing_recorded_records_nothing_an_older_nex_would_see() {
    let dir = read_by_hand("outside-older-reader", "# Hand\n");
    assert!(load_index(&dir).notes.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_name_of_a_note_that_was_read_and_removed_is_free() {
    let dir = read_by_hand("outside-name-free", "# Hand\nold\n");
    std::fs::remove_file(notes_dir(&dir).join("hand.md")).unwrap();
    assert_eq!(create(&dir, "Hand", "new\n", &Author::You, now_ms()).unwrap().file, "hand.md");
    assert!(marked(&dir, "hand.md").is_empty(), "compared with the new one, not with the old");

    // Nor does a retitled or moved note find what was known of another by its name.
    std::fs::create_dir_all(notes_dir(&dir).join("plans")).unwrap();
    for file in ["other.md", "plans/hand.md"] {
        write(&dir, file, "# Other\nold\n");
        assert!(marked(&dir, file).is_empty());
        std::fs::remove_file(notes_dir(&dir).join(file)).unwrap();
    }
    let moved = move_if(&dir, "hand.md", &Identity::of(&list(&dir).unwrap()[0]), "plans").unwrap();
    assert_eq!((moved.file.as_str(), marked(&dir, "plans/hand.md")), ("plans/hand.md", vec![]));
    let note = create(&dir, "Made", "", &Author::You, now_ms()).unwrap();
    assert_eq!(save(&dir, &note.file, "# Other\nmine\n", &Author::You, now_ms()).unwrap().file, "other.md");
    assert!(marked(&dir, "other.md").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_that_was_only_read_keeps_its_name_without_its_heading() {
    let dir = read_by_hand("outside-heading", "# Project plan\n\none\n");
    assert_eq!(save(&dir, "hand.md", "one\n", &Author::You, now_ms()).unwrap().file, "hand.md");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_marks_of_a_note_nothing_recorded_follow_it_and_go_with_it() {
    let dir = read_by_hand("outside-follow", "# Hand\none\n");
    write(&dir, "hand.md", "# Hand\none\ntheirs\n");
    assert_eq!(marked(&dir, "hand.md"), [2]);
    let id = |file: &str| Identity::of(&read_with_note(&dir, file).unwrap().1.unwrap());
    assert_eq!(move_if(&dir, "hand.md", &id("hand.md"), "plans").unwrap().file, "plans/hand.md");
    assert_eq!(marked(&dir, "plans/hand.md"), [2]);
    write(&dir, "plans/hand.md", "# Hand\none\ntheirs\nmore\n");
    assert_eq!(marked(&dir, "plans/hand.md"), [2, 3]);
    // Read, by id.
    let first = read_with_note(&dir, "plans/hand.md").unwrap().1.unwrap().fresh[0].id;
    seen(&dir, &[first]).unwrap();
    assert_eq!(marked(&dir, "plans/hand.md"), [3]);
    // Saved by you, it is recorded, its marks too.
    save(&dir, "plans/hand.md", "# Hand\none\ntheirs\nmore\nmine\n", &Author::You, now_ms()).unwrap();
    assert_eq!(marked(&dir, "plans/hand.md"), [3]);

    write(&dir, "gone.md", "# Gone\n");
    assert!(marked(&dir, "gone.md").is_empty());
    delete(&dir, "gone.md").unwrap();
    assert!(!std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap().contains("gone.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_emptied_for_a_moment_marks_nothing() {
    let dir = plan("outside-emptied");
    write(&dir, "plan.md", "");
    assert!(marked(&dir, "plan.md").is_empty());
    write(&dir, "plan.md", "# Plan\n\nmine\ntheirs\n");
    assert_eq!(marked(&dir, "plan.md"), [3], "not all of it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_still_being_written_is_waited_for() {
    let dir = plan("outside-slow");
    let long: String = (0..50).map(|i| format!("line {i}\n")).collect();
    save(&dir, "plan.md", &format!("# Plan\n{long}"), &Author::You, now_ms()).unwrap();
    // In three parts, with a pause longer than one look takes.
    let mut file = std::fs::File::create(notes_dir(&dir).join("plan.md")).unwrap();
    file.write_all(b"# Plan\nline 0\n").unwrap();
    let writer = std::thread::spawn(move || {
        for part in [&long["line 0\n".len()..], "theirs\n"] {
            std::thread::sleep(Duration::from_millis(60));
            file.write_all(part.as_bytes()).unwrap();
        }
    });
    let _ = read_with_note(&dir, "plan.md").unwrap();
    writer.join().unwrap();
    assert_eq!(marked(&dir, "plan.md"), [51]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_index_of_an_older_nex_marks_nothing_at_first() {
    let dir = plan("outside-older");
    let index = notes_dir(&dir).join(INDEX);
    let json = std::fs::read_to_string(&index).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(value["notes"]["plan.md"].as_object_mut().unwrap().remove("known").is_some());
    std::fs::write(&index, value.to_string()).unwrap();
    write(&dir, "plan.md", "# Plan\n\nmine\ntheirs\n");
    assert!(marked(&dir, "plan.md").is_empty());
    write(&dir, "plan.md", "# Plan\n\nmine\ntheirs\nmore\n");
    assert_eq!(marked(&dir, "plan.md"), [4]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_moved_or_renamed_note_is_compared_with_what_nex_wrote() {
    let dir = plan("outside-moved");
    save(&dir, "plan.md", "# Better\n\nmine\n", &Author::You, now_ms()).unwrap();
    write(&dir, "better.md", "# Better\n\nmine\ntheirs\n");
    assert_eq!(marked(&dir, "better.md"), [3]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reading_a_note_never_replaces_an_index_that_doesnt_load() {
    let dir = plan("outside-corrupt");
    let index = notes_dir(&dir).join(INDEX);
    for bytes in [&b"{ \"notes\": half of"[..], b"\xff\xfe"] {
        std::fs::write(&index, bytes).unwrap();
        write(&dir, "plan.md", "# Plan\n\nmine\ntheirs\n");
        let (text, note) = read_with_note(&dir, "plan.md").unwrap();
        assert_eq!((text.as_str(), note.unwrap().fresh), ("# Plan\n\nmine\ntheirs\n", vec![]));
        assert_eq!(std::fs::read(&index).unwrap(), bytes);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_index_that_cant_be_written_leaves_no_temporary_file() {
    let dir = plan("outside-leftover");
    let mut index = load_index(&dir);
    // What a file can't be renamed over: a folder with something in it.
    std::fs::remove_file(notes_dir(&dir).join(INDEX)).unwrap();
    std::fs::create_dir_all(notes_dir(&dir).join(INDEX).join("in the way")).unwrap();
    assert!(super::super::index::store_index(&dir, &mut index).is_err());
    assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_save_whose_index_cant_be_written_changes_nothing_and_isnt_taken_for_an_agents() {
    use std::os::unix::fs::PermissionsExt;
    let dir = plan("outside-save-fails");
    let id = Identity::of(&list(&dir).unwrap()[0]);
    // In a folder of its own, the note can be written where the index can't.
    move_if(&dir, "plan.md", &id, "plans").unwrap();
    let old = read(&dir, "plans/plan.md").unwrap();
    let in_plans = || {
        let mut names: Vec<_> = std::fs::read_dir(notes_dir(&dir).join("plans")).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        names
    };
    let allow = |mode| std::fs::set_permissions(notes_dir(&dir), std::fs::Permissions::from_mode(mode)).unwrap();
    for (new, file) in [("# Plan\n\nmine\ntyped\n", "plans/plan.md"), ("# Better\n\nmine\ntyped\n", "plans/better.md")] {
        let base = read(&dir, "plans/plan.md").unwrap();
        allow(0o555);
        let failed = save_over(&dir, "plans/plan.md", &base, new, &Author::You, now_ms());
        allow(0o755);
        assert!(failed.is_err());
        assert_eq!(read(&dir, "plans/plan.md").unwrap(), base);
        assert_eq!(in_plans(), ["plan.md"]);
        assert!(marked(&dir, "plans/plan.md").is_empty());
        // Tried again, as the pane does.
        let Saved::Written(note) = save_over(&dir, "plans/plan.md", &base, new, &Author::You, now_ms()).unwrap() else {
            panic!("the file is as it was");
        };
        assert_eq!(note.file, file);
        assert!(marked(&dir, file).is_empty(), "typed here");
    }
    assert_ne!(read(&dir, "plans/better.md").unwrap(), old);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_note_whose_index_cant_be_written_is_read_all_the_same() {
    use std::os::unix::fs::PermissionsExt;
    let dir = plan("outside-read-only");
    write(&dir, "plan.md", "# Plan\n\nmine\ntheirs\n");
    let allow = |mode| std::fs::set_permissions(notes_dir(&dir), std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    let read = read_with_note(&dir, "plan.md");
    allow(0o755);
    assert_eq!(read.unwrap().0, "# Plan\n\nmine\ntheirs\n");
    assert_eq!(marked(&dir, "plan.md"), [3]);
    let _ = std::fs::remove_dir_all(&dir);
}
