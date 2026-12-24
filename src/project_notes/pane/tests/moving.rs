//! A pane whose note is moved to another folder.

use super::*;
use crate::project_notes::pane::Handover;

#[test]
fn a_held_pane_saves_nothing_and_after_release_saves_to_the_new_file() {
    let (ctx, dir, mut pane) = open_plan("held");
    let file = pane.file().to_string();
    let top = notes::notes_dir(&dir);
    pane.hold(Handover::default());
    pane.insert_text("typed while held ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(100));
    pane.poll(&ctx);
    assert!(pane.settled() && pane.unsaved(), "no save started");
    assert!(!std::fs::read_to_string(top.join(&file)).unwrap().contains("typed while held"));

    let note = notes::move_if(&dir, &file, &Identity::of(pane.note().unwrap()), "plans").unwrap();
    pane.release(Some(&note));
    assert_eq!(pane.file(), note.file);
    wait(&ctx, &mut pane, |p| !p.unsaved());
    assert!(std::fs::read_to_string(top.join(&note.file)).unwrap().contains("typed while held"));
    assert!(!top.join(&file).exists(), "nothing is made at the old place");
}

#[test]
fn a_reread_begun_before_a_move_changes_nothing() {
    let (ctx, dir, mut pane) = open_plan("stale-read");
    let (file, before) = (pane.file().to_string(), pane.text());
    std::fs::write(notes::notes_dir(&dir).join(&file), "# Plan\nwhat the old place held\n").unwrap();
    pane.read_at = Instant::now() - Duration::from_secs(5);
    pane.refresh_if_stale();
    assert!(!pane.settled(), "a read is running");
    pane.hold(Handover::default());
    let note = pane.note().unwrap().clone();
    pane.release(Some(&note));
    wait(&ctx, &mut pane, |p| p.settled());
    assert_eq!(pane.text(), before);
}
