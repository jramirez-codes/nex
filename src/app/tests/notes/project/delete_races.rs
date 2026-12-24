//! A delete racing something else: a save that renames the note, a rename while the alert is
//! up, another note taking the old name, a listing or an open while the delete waits, and a
//! change to a note nothing records.

use std::time::{Duration, Instant};

use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::app::tests::notes::project::{
    ask, ask_delete, copies_of, identity, key, note_files, open_with_unsaved_typing, settle_jobs, until, window,
};
use crate::app::tests::{TempDir, TestApp};
use crate::project_notes::Folder;
use crate::session::PaneKind;

/// Replaces the focused note's text with one under another title, which a save renames the
/// file for.
/// The text keeps `dir`'s path, for [`copies_of`].
fn retitle(h: &mut TestApp, id: u64, dir: &TempDir) {
    let pane = h.app.panes.note_mut(id).unwrap();
    pane.select_all();
    pane.insert_text(&format!("# Renamed\ntyped just before the delete {}\n", dir.path().display()));
}

#[test]
fn a_save_that_renamed_the_note_before_the_delete_doesnt_keep_it_alive() {
    let (mut h, dir, file, _agents, id) = open_with_unsaved_typing();
    let which = identity(dir.path(), &file);
    retitle(&mut h, id, &dir);
    // The save of the retitling text starts and writes, its result not yet taken.
    h.frames(1);
    std::thread::sleep(Duration::from_millis(700));
    h.frames(1);
    until_saved_elsewhere(&dir, &file);
    assert_eq!(h.app.panes.note(id).unwrap().file(), file, "the pane hasn't heard of the new name");
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, Folder::local(dir.path().to_path_buf()), file, which);
    until(&mut h, "the renamed note is deleted", |_| note_files(&dir).is_empty());
    settle_jobs(&mut h);
    assert!(note_files(&dir).is_empty(), "{:?}", note_files(&dir));
    assert!(copies_of(&dir).is_empty(), "the copy goes once it's deleted: {:?}", copies_of(&dir));
}

/// Waits, without a frame, until `file` has been renamed.
fn until_saved_elsewhere(dir: &TempDir, file: &str) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while notes::notes_dir(dir.path()).join(file).exists() {
        assert!(Instant::now() < deadline, "the save never renamed {file}: {:?}", note_files(dir));
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_note_renamed_while_the_alert_is_up_is_still_deleted() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    retitle(&mut h, id, &dir);
    ask_delete(&mut h, agents, Folder::local(dir.path().to_path_buf()), &file);
    until(&mut h, "the save renames the note", |h| h.app.panes.note(id).is_some_and(|p| p.file() != file && !p.unsaved()));
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.app.panes.note(id).is_none(), "its pane is closed");
    until(&mut h, "the renamed note is deleted", |_| note_files(&dir).is_empty());
}

/// The note asked for was retitled while the alert was up, and another took its old file
/// name: the one asked for is deleted, and the new one, open in a pane, is left alone.
#[test]
fn a_new_note_that_took_the_old_name_is_not_deleted() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let which = identity(dir.path(), &file);
    let base = notes::read(dir.path(), &file).unwrap();
    notes::save_over(dir.path(), &file, &base, "# Better plan\n", &Author::You, now_ms()).unwrap();
    std::thread::sleep(Duration::from_millis(5));
    let new = notes::create(dir.path(), "Plan", "another\n", &Author::You, now_ms()).unwrap();
    assert_eq!(new.file, file, "the new note has the old name");
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: folder.clone(), file: file.clone() });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    until(&mut h, "the new note's text", |h| h.app.panes.note(id).unwrap().text().contains("another"));
    let ctx = h.ctx.clone();
    h.app.delete_note(&ctx, folder, file.clone(), which);
    until(&mut h, "the old note is deleted", |_| note_files(&dir) == [file.clone()]);
    settle_jobs(&mut h);
    assert!(h.app.panes.note(id).is_some(), "the new note's pane stays");
    assert!(notes::read(dir.path(), &file).unwrap().contains("another"));
}

/// Hold `dir`'s notes lock, as a writer in the middle of a write does: a delete waits for it.
#[cfg(unix)]
fn hold_notes_lock(dir: &std::path::Path) -> std::fs::File {
    let path = notes::notes_dir(dir).join(".lock");
    let file = std::fs::File::options().write(true).create(true).truncate(false).open(path).unwrap();
    assert!(nex_host::sys::try_lock(&file));
    file
}

#[cfg(unix)]
fn listed(h: &TestApp, folder: &Folder) -> Vec<notes::Note> {
    h.app.project_notes.notes(folder).unwrap_or_default().to_vec()
}

/// While a delete waits, the folder is still listed: the note stays out of the list and can't
/// be opened, and another note that takes its name shows.
#[test]
#[cfg(unix)]
fn a_note_being_deleted_is_neither_listed_nor_opened() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let all = notes::list(dir.path()).unwrap();
    h.app.project_notes.set(folder.clone(), all.clone());
    let held = hold_notes_lock(dir.path());
    ask_delete(&mut h, agents, folder.clone(), &file);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);

    h.app.project_notes.set(folder.clone(), all.clone());
    assert!(listed(&h, &folder).is_empty(), "a listing doesn't bring it back");
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: folder.clone(), file: file.clone() });
    assert_eq!(h.app.panes.ids(PaneKind::Note).count(), 0, "not opened");
    assert!(h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("being deleted")));

    let other = notes::Note { started_at: all[0].started_at + 1, ..all[0].clone() };
    h.app.project_notes.set(folder.clone(), vec![other.clone()]);
    assert_eq!(listed(&h, &folder), vec![other]);
    assert!(!h.app.project_notes.is_deleting(&folder, &file));

    drop(held);
    until(&mut h, "the delete", |_| note_files(&dir).is_empty());
}

/// A delete that fails puts the note's row back.
#[test]
#[cfg(unix)]
fn a_note_whose_delete_fails_is_listed_again() {
    use std::os::unix::fs::PermissionsExt;

    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let all = notes::list(dir.path()).unwrap();
    h.app.project_notes.set(folder.clone(), all.clone());
    let held = hold_notes_lock(dir.path());
    ask_delete(&mut h, agents, folder.clone(), &file);
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(listed(&h, &folder).is_empty());
    let notes_dir = notes::notes_dir(dir.path());
    std::fs::set_permissions(&notes_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    drop(held);
    until(&mut h, "the failure", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("Couldn't delete")));
    let back = listed(&h, &folder);
    std::fs::set_permissions(&notes_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(back, all);
    assert!(!h.app.project_notes.is_deleting(&folder, &file));
}

/// A hand-written note (nothing records it) that changes while the alert is up: it isn't
/// deleted, the toast says why, and its tab closes so that nothing writes the old text back.
#[test]
fn an_unrecorded_note_that_changed_closes_its_tab_and_says_why_it_stays() {
    let (mut h, dir, _file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let path = notes::notes_dir(dir.path()).join("hand.md");
    std::fs::write(&path, "# Hand\nby hand\n").unwrap();
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options().write(true).open(&path).unwrap().set_modified(an_hour_ago).unwrap();
    ask(&mut h, agents, crate::agents::Request::OpenNote { folder: folder.clone(), file: "hand.md".into() });
    let id = h.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    until(&mut h, "the note's text", |h| h.app.panes.note(id).unwrap().text().contains("by hand"));
    ask_delete(&mut h, agents, folder, "hand.md");
    std::fs::write(&path, "# Hand\nchanged outside\n").unwrap();
    until(&mut h, "the pane reads the change", |h| h.app.panes.note(id).unwrap().text().contains("changed outside"));
    key(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert!(h.app.panes.note(id).is_none(), "its tab is closed");
    until(&mut h, "the toast", |h| h.app.chrome.toast.as_ref().is_some_and(|t| t.text().contains("changed since you asked")));
    settle_jobs(&mut h);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# Hand\nchanged outside\n");
}
