//! Closing a note's pane, or quitting, while the note is being moved.

use std::time::Duration;

use egui::Event;
use nex_host::notes;

use super::moving::{ask_move, files, hold_lock, name_folder, text_of};
use super::*;

/// Where the move is when the pane goes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// A save is running, so the move hasn't started.
    BeforeSent,
    /// The move is under way.
    AfterSent,
}

/// An open note with typing, a move to `plans` chosen and held back at `when`, and more typed
/// since: the window, the folder, the note's file, its pane and the lock that holds it all.
fn held_move(recorded: bool, when: When) -> (TestApp, TempDir, String, u64, std::fs::File) {
    let (mut h, dir, mut file, agents) = window();
    if !recorded {
        file = "hand.md".into();
        std::fs::write(notes::notes_dir(dir.path()).join(&file), "# Hand\nwritten\n").unwrap();
    }
    let id = h.open_note(agents, dir.path(), file.clone());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    let held = hold_lock(dir.path());
    h.app.panes.note_mut(id).unwrap().insert_text("alpha ");
    if when == When::BeforeSent {
        std::thread::sleep(Duration::from_millis(700));
        h.frames(2);
    }
    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, "plans");
    h.frames(2);
    if when == When::AfterSent {
        until(&mut h, "the move under way", |h| h.app.note_move.sent());
    }
    h.app.panes.note_mut(id).unwrap().insert_text("omega ");
    (h, dir, file, id, held)
}

/// One note of that name, in `plans`, with everything typed.
fn check_moved(dir: &TempDir, file: &str, case: &str) {
    let moved = format!("plans/{file}");
    let found: Vec<String> = files(dir).into_iter().filter(|f| f.ends_with(file) || f.contains("untitled")).collect();
    assert_eq!(found, std::slice::from_ref(&moved), "{case}: {:?}", files(dir));
    let text = text_of(dir, &moved);
    assert!(text.contains("alpha") && text.contains("omega"), "{case}: {text:?}");
}

#[test]
fn closing_the_pane_during_a_move_makes_no_second_note() {
    for (recorded, when) in [(true, When::BeforeSent), (true, When::AfterSent), (false, When::BeforeSent), (false, When::AfterSent)] {
        let case = format!("recorded {recorded}, {when:?}");
        let (mut h, dir, file, id, held) = held_move(recorded, when);
        let count = files(&dir).len();
        let ctx = h.ctx.clone();
        h.app.close_pane(&ctx, id);
        h.frame(Vec::<Event>::new());
        h.frames(2);
        drop(held);
        until(&mut h, &case, |h| !h.app.note_move.busy());
        crate::project_notes::pane::finish_closes(Duration::from_secs(10));
        settle_jobs(&mut h);
        check_moved(&dir, &file, &case);
        assert_eq!(files(&dir).len(), count, "{case}: {:?}", files(&dir));
    }
}

#[test]
fn quitting_during_a_move_saves_the_new_path_and_makes_no_second_note() {
    for (recorded, when) in [(true, When::BeforeSent), (true, When::AfterSent), (false, When::BeforeSent), (false, When::AfterSent)] {
        let case = format!("recorded {recorded}, {when:?}");
        let (mut h, dir, file, _id, held) = held_move(recorded, when);
        let count = files(&dir).len();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(held);
        });
        let mut saved = Vec::new();
        h.app.quit_notes(|app| saved.push(app.snapshot_session().map(|s| s.to_json()).unwrap_or_default()));
        release.join().unwrap();
        check_moved(&dir, &file, &case);
        assert_eq!(files(&dir).len(), count, "{case}: {:?}", files(&dir));
        let last = saved.last().unwrap();
        assert!(last.contains(&format!("plans/{file}")), "{case}: {saved:?}");
    }
}

#[test]
fn a_note_being_moved_cannot_be_deleted() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let which = identity(dir.path(), &file);
    let held = hold_lock(dir.path());
    // Asked to delete before the move was chosen, confirmed after.
    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, "plans");
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder.clone(), file.clone(), which);
    h.frame(vec![]);
    let said = |h: &TestApp| h.app.chrome.toast.as_ref().map(|t| t.text().to_string()).unwrap_or_default();
    assert!(said(&h).contains("still being moved"), "{}", said(&h));
    h.app.chrome.toast = None;
    ask_delete(&mut h, agents, folder, &file);
    assert!(said(&h).contains("still being moved"), "{}", said(&h));
    assert!(!h.app.ssh_modal_open(), "no confirmation");
    drop(held);
    until(&mut h, "the move", |h| !h.app.note_move.busy());
    assert_eq!(files(&dir), [format!("plans/{file}")]);
}

#[test]
fn quitting_before_the_move_is_over_keeps_a_copy_of_the_typing() {
    let (mut h, dir, file, _id, held) = held_move(true, When::AfterSent);
    // The quit's wait ends first: the process would end here, with the write still to come.
    h.app.finish_notes_on_exit(Duration::from_millis(200));
    let kept = || copies().into_iter().filter(|p| std::fs::read_to_string(p).is_ok_and(|t| t.contains("omega"))).count();
    assert_eq!(kept(), 1, "{:?}", copies());
    // When it does go on, the text is in the note and the copy goes.
    drop(held);
    until(&mut h, "the move", |h| !h.app.note_move.busy());
    crate::project_notes::pane::finish_closes(Duration::from_secs(10));
    check_moved(&dir, &file, "quit");
    assert_eq!(kept(), 0, "{:?}", copies());
}
