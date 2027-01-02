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
    write(&dir, "plan.md", "# Plan\nline 0\n");
    let path = notes_dir(&dir).join("plan.md");
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(5));
        std::fs::write(path, format!("# Plan\n{long}theirs\n")).unwrap();
    });
    let _ = read_with_note(&dir, "plan.md").unwrap();
    writer.join().unwrap();
    assert!(marked(&dir, "plan.md").contains(&51));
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
