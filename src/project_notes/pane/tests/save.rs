//! Saving while the pane is open: what gets written, and what happens when the file was changed,
//! renamed or deleted, or the host was lost.

use super::*;

#[test]
fn opens_a_note_and_saves_what_is_typed() {
    let ctx = egui::Context::default();
    let dir = temp_dir("open");
    let made = notes::create(&dir, "Plan", "first words\n", &Author::You, now_ms()).expect("the note is made");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file.clone());
    assert!(!pane.loaded);
    assert_eq!(pane.title(), "Untitled");
    wait(&ctx, &mut pane, |p| p.loaded);
    assert_eq!(pane.title(), "Plan");
    assert_eq!(pane.editor.text(), notes::read(&dir, &made.file).expect("the file"));

    pane.insert_text("more ");
    assert!(pane.unsaved());
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    let puts = wait(&ctx, &mut pane, |p| !p.unsaved());
    assert_eq!(puts.len(), 1);
    let text = notes::read(&dir, &puts[0].1.file).expect("the saved file");
    assert!(text.contains("more "), "{text}");
    assert_eq!(pane.saved_text, text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_renamed_under_the_pane_is_followed_and_nothing_typed_is_lost() {
    let (ctx, dir, mut pane) = open_plan("renamed");
    let old = pane.file().to_string();
    // An agent gives it a new title: its file is renamed.
    notes::save(&dir, &old, "# Plan B\n\nfirst words\nagent line\n", &agent(), now_ms()).expect("the agent's edit");
    pane.insert_text("mine ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    wait(&ctx, &mut pane, |p| p.conflict.is_some());
    assert_eq!(pane.file(), "plan-b.md");
    assert!(pane.text().contains("mine "), "typed text stays in the editor");
    // No save is started again and again.
    let writes = pane.writes;
    for _ in 0..20 {
        pane.poll(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(pane.writes, writes);
    // Keeping mine writes it over the new file.
    pane.keep_mine(&ctx);
    wait(&ctx, &mut pane, |p| !p.unsaved());
    let text = notes::read(&dir, "plan-b.md").expect("the renamed file");
    assert!(text.contains("mine "), "{text}");
    assert_eq!(md_files(&dir), ["plan-b.md"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_deleted_note_is_made_again_from_the_editor() {
    let (ctx, dir, mut pane) = open_plan("deleted");
    let old = pane.file().to_string();
    std::fs::remove_file(notes::notes_dir(&dir).join(&old)).expect("the file goes");
    pane.insert_text("typed after ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    let puts = wait(&ctx, &mut pane, |p| p.recreated_at.is_some());
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].0, old);
    let files = md_files(&dir);
    assert_eq!(files, [pane.file().to_string()]);
    let text = notes::read(&dir, pane.file()).expect("the new note");
    assert!(text.contains("typed after "), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_change_made_outside_is_not_overwritten_until_chosen() {
    let (ctx, dir, mut pane) = open_plan("conflict");
    let file = pane.file().to_string();
    let theirs = "# Plan\n\nfirst words\nagent line\n";
    notes::save(&dir, &file, theirs, &agent(), now_ms()).expect("the agent's edit");
    pane.insert_text("mine ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    wait(&ctx, &mut pane, |p| p.conflict.is_some());
    assert_eq!(notes::read(&dir, &file).expect("the file"), theirs, "nothing was written");

    // Use theirs: the editor has the agent's text.
    pane.use_theirs();
    assert_eq!(pane.text(), theirs);
    assert!(!pane.unsaved());

    // Again, and keep mine.
    pane.insert_text("mine ");
    notes::save(&dir, &file, "# Plan\n\nsecond agent edit\n", &agent(), now_ms()).expect("another edit");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    wait(&ctx, &mut pane, |p| p.conflict.is_some());
    pane.keep_mine(&ctx);
    wait(&ctx, &mut pane, |p| !p.unsaved());
    // Mine may have changed the title (the caret can be on its line), renaming the file:
    // read whatever the pane's file is now.
    assert!(notes::read(&dir, pane.file()).expect("the file").contains("mine "));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_next_save_is_based_on_what_this_one_wrote() {
    let (ctx, dir, mut pane) = open_plan("base");
    pane.insert_text("mine ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    wait(&ctx, &mut pane, |p| !p.unsaved());
    let written = notes::read(&dir, pane.file()).expect("the file");
    assert_eq!(pane.saved_text, written);
    // An agent writes in the gap after that save: the next save doesn't overwrite it.
    notes::save(&dir, pane.file(), "# Plan\n\nthe agent's\n", &agent(), now_ms()).expect("the agent's edit");
    pane.insert_text("more ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    wait(&ctx, &mut pane, |p| p.conflict.is_some());
    assert!(notes::read(&dir, pane.file()).expect("the file").contains("the agent's"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_that_loses_the_connection_keeps_the_text() {
    let (ctx, dir, mut pane) = open_plan("lost-connection");
    wait(&ctx, &mut pane, |p| p.loaded);
    pane.insert_text("kept ");
    let before = pane.text();
    let files = md_files(&dir);
    let gone = io::Error::new(io::ErrorKind::NotConnected, "Not connected to example-host: gone");
    assert!(pane.saved(Err(gone)).is_none());
    assert_eq!(pane.text(), before);
    assert_eq!(pane.error.as_deref(), Some("Not connected to example-host: gone"));
    let due = pane.due_at.expect("a retry is due").saturating_duration_since(Instant::now());
    assert!(due > RETRY_AFTER - Duration::from_secs(1) && due <= RETRY_AFTER, "{due:?}");
    assert_eq!(md_files(&dir), files);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_made_again_has_its_heading_once() {
    let dir = temp_dir("remade");
    let text = "intro\n\n# Plan\nbody\n";
    let Done::Recreated(note, _) = save_job(&Folder::local(dir.clone()), "", None, "", text, &store::make_key()).expect("made") else {
        panic!("not made")
    };
    assert_eq!(notes::read(&dir, &note.file).expect("the file"), text);
    let _ = std::fs::remove_dir_all(&dir);
}
