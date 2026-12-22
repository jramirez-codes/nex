//! Tests of making notes.

use super::*;

#[test]
fn create_lists_and_never_overwrites() {
    let dir = tmp("notes-create");
    let note = create(&dir, "Wave 5 ideas", "- [ ] one\n", &agent(), now_ms()).unwrap();
    assert_eq!(note.file, "wave-5-ideas.md");
    assert_eq!(read(&dir, &note.file).unwrap(), "# Wave 5 ideas\n\n- [ ] one\n");
    let again = create(&dir, "Wave 5 ideas", "", &Author::You, now_ms()).unwrap();
    assert_eq!(again.file, "wave-5-ideas-2.md");
    assert_eq!(read(&dir, &again.file).unwrap(), "# Wave 5 ideas\n");
    let blank = create(&dir, "  ", "", &Author::You, 5).unwrap();
    assert_eq!((blank.file.as_str(), blank.title.as_str()), ("untitled.md", UNTITLED));
    let listed = list(&dir).unwrap();
    assert_eq!(listed.len(), 3);
    let first = listed.iter().find(|n| n.file == "wave-5-ideas.md").unwrap();
    assert_eq!(first.title, "Wave 5 ideas");
    assert_eq!(first.started_by, Some(agent()));
    assert_eq!(first.edited_by, Some(agent()));
    assert_eq!((first.checked, first.boxes), (0, 1));
    assert_eq!(first.started_at, first.edited_at);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_body_with_its_own_heading_is_kept_verbatim() {
    let dir = tmp("notes-heading");
    let note = create(&dir, "Ignored", "\n# Mine\n\ntext\n", &Author::You, now_ms()).unwrap();
    assert_eq!((note.file.as_str(), note.title.as_str()), ("mine.md", "Mine"));
    assert_eq!(read(&dir, "mine.md").unwrap(), "\n# Mine\n\ntext\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_remade_note_keeps_its_text_as_it_was() {
    let dir = tmp("notes-remake");
    let text = "intro line\n\n# Plan\n\n- [ ] one\n";
    let note = remake(&dir, text, &Author::You, now_ms()).unwrap();
    assert_eq!((note.file.as_str(), note.title.as_str()), ("plan.md", "Plan"));
    assert_eq!(read(&dir, &note.file).unwrap(), text);
    let bare = remake(&dir, "just words\n", &Author::You, now_ms()).unwrap();
    assert_eq!(read(&dir, &bare.file).unwrap(), "just words\n");
    assert_eq!(bare.title, UNTITLED);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_creates_all_land() {
    let dir = tmp("notes-race-create");
    let threads: Vec<_> = (0..2)
        .map(|t| {
            let dir = dir.clone();
            std::thread::spawn(move || {
                for i in 0..50 {
                    create(&dir, &format!("Note {t} {i}"), "", &agent(), now_ms()).unwrap();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let notes = list(&dir).unwrap();
    assert_eq!(notes.len(), 100);
    assert!(notes.iter().all(|n| n.started_by.is_some()));
    assert!(leftovers(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_keyed_make_is_made_once() {
    let dir = tmp("notes-keyed");
    let a = create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), Some("k1")).unwrap();
    let b = create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), Some("k1")).unwrap();
    assert_eq!(a.file, b.file);
    assert_eq!(md_count(&dir), 1);
    let c = create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), Some("k2")).unwrap();
    assert_ne!(c.file, a.file);
    create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), None).unwrap();
    create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), None).unwrap();
    assert_eq!(md_count(&dir), 4);
    let _ = std::fs::remove_dir_all(&dir);

    let dir = tmp("notes-keyed-remake");
    let a = remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), Some("k1")).unwrap();
    let b = remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), Some("k1")).unwrap();
    assert_eq!(a.file, b.file);
    assert_eq!(md_count(&dir), 1);
    let c = remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), Some("k2")).unwrap();
    assert_ne!(c.file, a.file);
    remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), None).unwrap();
    remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), None).unwrap();
    assert_eq!(md_count(&dir), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_keyed_make_whose_note_was_saved_or_renamed_finds_it() {
    let dir = tmp("notes-keyed-saved");
    let t = now_ms();
    let first = create_keyed(&dir, "Plan", "", &agent(), t, Some("k1")).unwrap();
    let moved = save(&dir, &first.file, "# Better plan\n", &agent(), t + 1).unwrap();
    assert_eq!(moved.file, "better-plan.md");
    let again = create_keyed(&dir, "Plan", "", &agent(), t + 2, Some("k1")).unwrap();
    assert_eq!(again.file, "better-plan.md");
    assert_eq!(md_count(&dir), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_keyed_make_whose_file_is_gone_makes_it_anew() {
    let dir = tmp("notes-keyed-gone");
    let first = create_keyed(&dir, "Plan", "", &agent(), now_ms(), Some("k1")).unwrap();
    std::fs::remove_file(notes_dir(&dir).join(&first.file)).unwrap();
    let again = create_keyed(&dir, "Plan", "", &agent(), now_ms(), Some("k1")).unwrap();
    assert!(notes_dir(&dir).join(&again.file).exists());
    assert_eq!(md_count(&dir), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_notes_folder_ignores_nexs_files() {
    let dir = tmp("notes-gitignore");
    create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
    let ignore = notes_dir(&dir).join(GITIGNORE);
    let text = std::fs::read_to_string(&ignore).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.contains(&".lock") && lines.contains(&"index.json") && lines.contains(&".*.tmp"));
    assert!(!lines.iter().any(|l| l.contains("*.md") && !l.starts_with('#')));
    assert_eq!(list(&dir).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&dir);

    let dir = tmp("notes-gitignore-own");
    std::fs::create_dir_all(notes_dir(&dir)).unwrap();
    std::fs::write(notes_dir(&dir).join(GITIGNORE), "mine\n").unwrap();
    create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
    assert_eq!(std::fs::read_to_string(notes_dir(&dir).join(GITIGNORE)).unwrap(), "mine\n");
    let _ = std::fs::remove_dir_all(&dir);

    let dir = tmp("notes-gitignore-late");
    create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
    std::fs::remove_file(notes_dir(&dir).join(GITIGNORE)).unwrap();
    save(&dir, "plan.md", "# Plan\n\nx\n", &agent(), now_ms()).unwrap();
    assert!(notes_dir(&dir).join(GITIGNORE).exists());
    let _ = std::fs::remove_dir_all(&dir);
}
