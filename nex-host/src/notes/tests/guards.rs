//! What is and isn't read: names typed and files given, linked folders, and the limit.

use super::super::listing::list_up_to;
use super::folders::{by_hand, files};
use super::*;

#[test]
fn a_name_ending_in_md_is_a_path() {
    let dir = tmp("notes-find-path");
    by_hand(&dir, "archive/plan.md", "# plan.md\n");
    by_hand(&dir, "archive/other.md", "# Other\n");
    // Neither another folder's file name nor a title.
    assert!(find(&dir, "plan.md").unwrap().is_none());
    for name in ["archive/plan.md", "archive/plan", "plan"] {
        assert_eq!(find(&dir, name).unwrap().unwrap().file, "archive/plan.md", "{name}");
    }
    assert_eq!(find(&dir, "other").unwrap().unwrap().file, "archive/other.md");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reading_with_metadata_takes_only_the_exact_file() {
    let dir = tmp("notes-get");
    by_hand(&dir, "archive/plan.md", "# Plan\n");
    assert_eq!(read_with_note(&dir, "plan.md").unwrap_err().kind(), io::ErrorKind::NotFound);
    let (text, note) = read_with_note(&dir, "archive/plan.md").unwrap();
    let note = note.unwrap();
    assert_eq!((text.as_str(), note.file.as_str(), note.title.as_str()), ("# Plan\n", "archive/plan.md", "Plan"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_path_through_a_linked_folder_is_refused() {
    let dir = tmp("notes-linked");
    let outside = tmp("notes-linked-outside");
    std::fs::create_dir_all(outside.join("sub")).unwrap();
    std::fs::write(outside.join("x.md"), "# Outside\n").unwrap();
    std::fs::write(outside.join("sub/x.md"), "# Outside\n").unwrap();
    create(&dir, "Kept", "", &agent(), 1).unwrap();
    std::os::unix::fs::symlink(&outside, notes_dir(&dir).join("linked")).unwrap();
    let identity = Identity { started_at: 1, started_by: Some(agent()) };
    let kind = io::ErrorKind::InvalidInput;
    for file in ["linked/x.md", "linked/sub/x.md"] {
        assert_eq!(read(&dir, file).map(|_| ()).unwrap_err().kind(), kind, "read {file}");
        assert_eq!(read_with_note(&dir, file).map(|_| ()).unwrap_err().kind(), kind, "read_with_note {file}");
        assert_eq!(save(&dir, file, "# x", &agent(), 1).map(|_| ()).unwrap_err().kind(), kind, "save {file}");
        assert_eq!(delete(&dir, file).unwrap_err().kind(), kind, "delete {file}");
        assert_eq!(delete_if(&dir, file, &identity).map(|_| ()).unwrap_err().kind(), kind, "delete_if {file}");
        assert_eq!(move_if(&dir, file, &identity, "").map(|_| ()).unwrap_err().kind(), kind, "move_if {file}");
    }
    assert_eq!(std::fs::read_to_string(outside.join("x.md")).unwrap(), "# Outside\n");
    assert_eq!(std::fs::read_to_string(outside.join("sub/x.md")).unwrap(), "# Outside\n");
    assert_eq!(files(&dir), ["kept.md"]);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&outside);
}

#[cfg(unix)]
#[test]
fn a_linked_notes_folder_still_works() {
    let dir = tmp("notes-folder-link");
    let real = tmp("notes-folder-real");
    std::fs::create_dir_all(dir.join(".nex")).unwrap();
    std::fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, notes_dir(&dir)).unwrap();
    let made = create(&dir, "Plan", "", &agent(), 1).unwrap();
    let moved = move_if(&dir, &made.file, &Identity::of(&made), "plans").unwrap();
    assert_eq!(read(&dir, &moved.file).unwrap(), "# Plan\n");
    delete(&dir, &moved.file).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&real);
}

#[cfg(windows)]
#[test]
fn a_drive_is_refused() {
    let dir = tmp("notes-drive");
    assert_eq!(read(&dir, "C:/x.md").unwrap_err().kind(), io::ErrorKind::InvalidInput);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folders_are_read_shallowest_first_up_to_a_limit() {
    let dir = tmp("notes-limit");
    for file in ["a.md", "b.md", "plans/p1.md", "plans/p2.md", "plans/deep/d.md", "zeta/z.md", "node_modules/n.md", "plans/node_modules/m.md"] {
        by_hand(&dir, file, "# x\n");
    }
    let read_up_to = |max| {
        let mut files: Vec<String> = list_up_to(&dir, max).unwrap().into_iter().map(|n| n.file).collect();
        files.sort();
        files
    };
    // The top is always read whole.
    assert_eq!(read_up_to(0), ["a.md", "b.md"]);
    assert_eq!(read_up_to(1), ["a.md", "b.md", "plans/p1.md"]);
    assert_eq!(read_up_to(3), ["a.md", "b.md", "plans/p1.md", "plans/p2.md", "zeta/z.md"]);
    let all = ["a.md", "b.md", "plans/deep/d.md", "plans/p1.md", "plans/p2.md", "zeta/z.md"];
    assert_eq!(read_up_to(100), all);
    assert_eq!(files(&dir), all);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_that_isnt_listed_takes_no_note() {
    let dir = tmp("notes-not-listed");
    let made = create(&dir, "Plan", "", &agent(), 1).unwrap();
    for folder in ["node_modules", "plans/Node_Modules/x"] {
        assert_eq!(move_if(&dir, &made.file, &Identity::of(&made), folder).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{folder}");
    }
    assert_eq!(files(&dir), ["plan.md"]);
    let _ = std::fs::remove_dir_all(&dir);
}
