//! Moving into a taken name, tidying after a move that failed, and undoing one.

use super::folders::{by_hand, move_note, tree};
use super::*;

#[test]
fn a_clash_keeps_the_whole_of_a_name_nex_didnt_number() {
    let dir = tmp("notes-clash-name");
    by_hand(&dir, "plans/2026-12-24.md", "# Other\n");
    by_hand(&dir, "2026-12-24.md", "# Journal\n");
    let journal = find(&dir, "2026-12-24.md").unwrap().unwrap();
    assert_eq!(move_note(&dir, &journal, "plans").unwrap().file, "plans/2026-12-24-2.md");

    by_hand(&dir, "plans/plan-2.md", "# Taken\n");
    by_hand(&dir, "plan-2.md", "# Plan\n");
    let plan = find(&dir, "plan-2.md").unwrap().unwrap();
    assert_eq!(move_note(&dir, &plan, "plans").unwrap().file, "plans/plan.md");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_moved_note_keeps_the_lines_you_havent_read() {
    let dir = tmp("notes-move-fresh");
    let made = create(&dir, "Plan", "mine\n", &Author::You, 1).unwrap();
    save(&dir, &made.file, "# Plan\n\nmine\ntheirs\n", &agent(), 2).unwrap();
    let before = read_with_note(&dir, "plan.md").unwrap().1.unwrap().fresh;
    assert_eq!(before.iter().map(|f| f.line).collect::<Vec<_>>(), [3]);
    let moved = move_note(&dir, &made, "plans").unwrap();
    assert_eq!(read_with_note(&dir, &moved.file).unwrap().1.unwrap().fresh, before);
    // Read before the move, told of after it.
    seen(&dir, &[before[0].id]).unwrap();
    assert!(read_with_note(&dir, &moved.file).unwrap().1.unwrap().fresh.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_name_too_long_leaves_nothing_behind() {
    let dir = tmp("notes-move-long");
    let made = create(&dir, "Plan", "", &agent(), 1).unwrap();
    let before = tree(&dir);
    move_note(&dir, &made, &format!("new/{}", "a".repeat(300))).unwrap_err();
    assert_eq!(tree(&dir), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Move the note in `from` to `b` while `locked` (in the notes folder) can't be written, and
/// check nothing came of it. Not as root, who can write it anyway.
#[cfg(unix)]
fn a_move_that_cant_write(name: &str, locked: &str) {
    use std::os::unix::fs::PermissionsExt;

    let dir = tmp(name);
    let made = create(&dir, "Plan", "body", &agent(), 1).unwrap();
    let inside = move_note(&dir, &made, "a").unwrap();
    let before = tree(&dir);
    let index = std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap();
    // Made now, so that the move doesn't have to make it where it can't.
    std::fs::create_dir(notes_dir(&dir).join("b")).unwrap();
    let path = notes_dir(&dir).join(locked);
    let mode = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
    mode(0o555);
    if std::fs::write(path.join("probe"), "").is_err() {
        let err = move_note(&dir, &inside, "b").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{err}");
        mode(0o755);
        // With the notes folder locked, the move couldn't remove the empty `b` either.
        let _ = std::fs::remove_dir(notes_dir(&dir).join("b"));
        assert_eq!(tree(&dir), before);
        assert_eq!(std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap(), index);
        assert_eq!(read(&dir, "a/plan.md").unwrap(), "# Plan\n\nbody");
        assert_eq!(list(&dir).unwrap().remove(0).started_by, Some(agent()));
        assert_eq!(super::folders::files(&dir), ["a/plan.md"]);
    }
    mode(0o755);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_move_whose_index_cant_be_written_is_undone() {
    // The notes folder itself: the note can be renamed between folders, the index not rewritten.
    a_move_that_cant_write("notes-move-no-index", "");
}

#[cfg(unix)]
#[test]
fn a_move_whose_rename_fails_leaves_no_placeholder() {
    a_move_that_cant_write("notes-move-no-rename", "a");
}
