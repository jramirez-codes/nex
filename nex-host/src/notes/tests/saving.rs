//! Tests of saving notes.

use super::*;

#[test]
fn saving_keeps_or_renames() {
    let dir = tmp("notes-save");
    let t = now_ms();
    create(&dir, "Plan", "", &Author::You, t).unwrap();
    create(&dir, "Other", "", &Author::You, t).unwrap();

    let same = save(&dir, "plan.md", "# Plan\n\nmore\n", &agent(), t + 10).unwrap();
    assert_eq!(same.file, "plan.md");
    assert_eq!(same.edited_by, Some(agent()));
    assert_eq!(same.started_by, Some(Author::You));

    let moved = save(&dir, "plan.md", "# Better plan\n", &agent(), t + 20).unwrap();
    assert_eq!(moved.file, "better-plan.md");
    assert!(!notes_dir(&dir).join("plan.md").exists());
    assert!(!load_index(&dir).notes.contains_key("plan.md"));
    let found = find(&dir, "better-plan").unwrap().unwrap();
    assert_eq!((found.started_by, found.edited_by), (Some(Author::You), Some(agent())));

    let clash = save(&dir, "better-plan.md", "# Other\n", &agent(), t + 30).unwrap();
    assert_eq!(clash.file, "other-2.md");
    assert_eq!(read(&dir, "other.md").unwrap(), "# Other\n");
    // A numbered file keeps its name while its title's slug still fits.
    assert_eq!(save(&dir, "other-2.md", "# Other\n\nx\n", &agent(), t + 40).unwrap().file, "other-2.md");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_save_that_waited_for_the_lock_is_still_nexs() {
    let dir = tmp("notes-lock-wait");
    let made = create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
    let held = lock(&dir).unwrap();
    let (d, f) = (dir.clone(), made.file.clone());
    let saver = std::thread::spawn(move || save(&d, &f, "# Plan\nx\n", &agent(), now_ms()).unwrap());
    std::thread::sleep(Duration::from_millis(SLACK_MS + 300));
    drop(held);
    saver.join().unwrap();
    let listed = list(&dir).unwrap().remove(0);
    assert_eq!(listed.edited_by, Some(agent()), "taken for an edit outside nex");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saves_and_creates_together_keep_the_index() {
    let dir = tmp("notes-race-save");
    create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
    let saver = {
        let dir = dir.clone();
        std::thread::spawn(move || {
            for i in 0..50 {
                save(&dir, "plan.md", &format!("# Plan\n\n{i}\n"), &agent(), now_ms()).unwrap();
            }
        })
    };
    for i in 0..50 {
        create(&dir, &format!("Other {i}"), "", &Author::You, now_ms()).unwrap();
    }
    saver.join().unwrap();
    let index: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap()).unwrap();
    assert_eq!(index["notes"].as_object().unwrap().len(), 51);
    assert!(leftovers(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_without_a_heading_keeps_its_name() {
    let dir = tmp("notes-no-heading");
    let folder = notes_dir(&dir);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.md"), "old\n").unwrap();
    std::fs::write(folder.join("my-plan-2.md"), "old\n").unwrap();
    assert_eq!(save(&dir, "notes.md", "just text\n", &agent(), now_ms()).unwrap().file, "notes.md");
    assert_eq!(save(&dir, "my-plan-2.md", "just text\n", &agent(), now_ms()).unwrap().file, "my-plan-2.md");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_over_a_base() {
    let dir = tmp("notes-save-over");
    let t = now_ms();
    create(&dir, "Plan", "", &Author::You, t).unwrap();
    let base = read(&dir, "plan.md").unwrap();
    let Saved::Written(note) = save_over(&dir, "plan.md", &base, "# Plan\n\nmine\n", &agent(), t + 1).unwrap() else { panic!("written") };
    assert_eq!(note.edited_by, Some(agent()));
    assert_eq!(read(&dir, "plan.md").unwrap(), "# Plan\n\nmine\n");

    save(&dir, "plan.md", "# Plan\n\ntheirs\n", &Author::You, t + 2).unwrap();
    match save_over(&dir, "plan.md", "# Plan\n\nmine\n", "# Plan\n\nlost\n", &agent(), t + 3).unwrap() {
        Saved::Changed { text, note } => {
            assert_eq!(text, "# Plan\n\ntheirs\n");
            assert_eq!(note.file, "plan.md");
        }
        Saved::Written(_) => panic!("must not overwrite"),
    }
    assert_eq!(read(&dir, "plan.md").unwrap(), "# Plan\n\ntheirs\n");
    assert_eq!(save_over(&dir, "gone.md", "", "# x", &agent(), t).unwrap_err().kind(), io::ErrorKind::NotFound);
    let _ = std::fs::remove_dir_all(&dir);
}
