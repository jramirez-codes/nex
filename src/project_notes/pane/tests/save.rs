//! Saving while the pane is open: what gets written, and what happens when the file was deleted or
//! the host was lost.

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
    wait(&ctx, &mut pane, |p| !p.unsaved());
    let text = notes::read(&dir, pane.file()).expect("the file");
    assert!(text.contains("the agent's") && text.contains("more "), "{text}");
    assert_eq!(pane.text(), text);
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
