//! Tests of listing, reading and finding notes.

use super::*;

#[test]
fn an_outside_edit_has_no_author() {
    let dir = tmp("notes-outside");
    let t = now_ms();
    create(&dir, "Plan", "", &Author::You, t).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(10);
    std::fs::File::options().write(true).open(notes_dir(&dir).join("plan.md")).unwrap().set_modified(later).unwrap();
    let note = list(&dir).unwrap().remove(0);
    assert_eq!(note.edited_by, None);
    assert_eq!(note.edited_at, u64::try_from(later.duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap());
    assert_eq!(note.started_by, Some(Author::You));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_or_corrupt_index_is_no_error() {
    let dir = tmp("notes-index");
    create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
    let index = notes_dir(&dir).join(INDEX);
    std::fs::remove_file(&index).unwrap();
    let notes = list(&dir).unwrap();
    assert_eq!((notes.len(), notes[0].started_by.clone()), (1, None));
    std::fs::write(&index, "{nope").unwrap();
    assert_eq!(list(&dir).unwrap()[0].started_by, None);
    save(&dir, "plan.md", "# Plan\nx\n", &agent(), now_ms()).unwrap();
    let fixed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&index).unwrap()).unwrap();
    assert_eq!(fixed["version"], 1);
    // Who started it is still unknown; who edited it isn't.
    assert!(fixed["notes"]["plan.md"]["started_by"].is_null());
    assert_eq!(fixed["notes"]["plan.md"]["edited_by"]["kind"], "agent");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_markdown_files_are_notes() {
    let dir = tmp("notes-only-md");
    assert!(list(&dir).unwrap().is_empty());
    let folder = notes_dir(&dir);
    std::fs::create_dir_all(folder.join("sub.md")).unwrap();
    std::fs::write(folder.join("README.txt"), "x").unwrap();
    std::fs::write(folder.join(".hidden.md"), "x").unwrap();
    std::fs::write(folder.join("real.md"), "no heading\n").unwrap();
    let notes = list(&dir).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!((notes[0].file.as_str(), notes[0].title.as_str()), ("real.md", "real"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_outside_the_notes_folder_or_hidden_are_refused() {
    let dir = tmp("notes-names");
    for bad in ["../x.md", "/x.md", ".git/x.md", "plain.txt"] {
        assert_eq!(read(&dir, bad).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad}");
        assert_eq!(save(&dir, bad, "# x", &Author::You, 1).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad}");
    }
    for missing in ["missing.md", "a/b.md"] {
        assert_eq!(save(&dir, missing, "# x", &Author::You, 1).unwrap_err().kind(), io::ErrorKind::NotFound, "{missing}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finding_by_file_stem_or_title() {
    let dir = tmp("notes-find");
    create(&dir, "Release Checklist", "", &Author::You, now_ms()).unwrap();
    for name in ["release-checklist.md", "release-checklist", "release checklist"] {
        assert_eq!(find(&dir, name).unwrap().unwrap().file, "release-checklist.md", "{name}");
    }
    assert!(find(&dir, "nope").unwrap().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
