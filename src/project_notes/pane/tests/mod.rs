//! Tests of the notes pane.

use std::path::PathBuf;
use std::time::Duration;

use egui::{Key, Modifiers, Pos2, Rect, Vec2};
use nex_host::notes::{self, Saved};
use nex_host::util::now_ms;

use super::*;
use crate::project_notes::Author;
use crate::project_notes::pane::close::{CLOSES, Close, spawn_close};
use crate::project_notes::pane::copies::write_copy;
use crate::project_notes::pane::notice::conflict_slots;
use crate::project_notes::pane::paint::column;
use crate::project_notes::pane::save::{RETRY_AFTER, SAVE_AFTER, save_job};

#[test]
fn a_narrow_conflict_row_keeps_both_choices_whole() {
    // Wide: the label, then both choices against the right edge.
    let wide = conflict_slots(0.0, 600.0, 140.0, [70.0, 65.0]);
    assert_eq!(wide.choices, [(455.0, 525.0), (535.0, 600.0)]);
    assert_eq!(wide.label, Some(305.0));
    // Too narrow for the label: it goes, and both choices are still whole and inside.
    let narrow = conflict_slots(44.0, 260.0, 140.0, [70.0, 65.0]);
    assert_eq!(narrow.label, None);
    assert_eq!(narrow.choices, [(115.0, 185.0), (195.0, 260.0)]);
    assert!(narrow.choices.iter().all(|&(l, r)| l >= 44.0 && r <= 260.0 && r - l > 60.0));
}

#[test]
fn the_column_is_centred_and_never_wider_than_the_page() {
    let wide = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 600.0)));
    assert_eq!(wide, (160.0, 840.0));
    let narrow = column(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 600.0)));
    assert_eq!(narrow, (28.0, 272.0));
}

/// Poll `pane` until `done` holds, sleeping a little between polls.
fn wait(ctx: &egui::Context, pane: &mut NotePane, done: impl Fn(&NotePane) -> bool) -> Vec<(String, Note)> {
    let mut puts = Vec::new();
    for _ in 0..500 {
        puts.extend(pane.poll(ctx));
        if done(pane) {
            return puts;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the note pane never got there");
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nex-note-pane-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temp folder");
    dir
}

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
fn closing_saves_unsaved_text() {
    let ctx = egui::Context::default();
    let dir = temp_dir("close");
    let made = notes::create(&dir, "Plan", "", &Author::You, now_ms()).expect("the note is made");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file.clone());
    wait(&ctx, &mut pane, |p| p.loaded);
    pane.insert_text("written at the end");
    drop(pane);
    let text = notes::read(&dir, &made.file).expect("the file");
    assert!(text.contains("written at the end"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_note_is_made_in_the_folder() {
    let ctx = egui::Context::default();
    let dir = temp_dir("new");
    let mut pane = NotePane::create(&ctx, Folder::local(dir.clone()));
    let puts = wait(&ctx, &mut pane, |p| p.loaded);
    assert_eq!(pane.file(), "untitled.md");
    assert_eq!(puts.len(), 1);
    assert_eq!(puts[0].0, "");
    assert!(notes::notes_dir(&dir).join("untitled.md").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

fn agent() -> Author {
    Author::Agent { name: "builder".into(), cli: Some("claude".into()) }
}

/// An open, loaded pane over a note "Plan" in a fresh folder.
fn open_plan(name: &str) -> (egui::Context, PathBuf, NotePane) {
    let ctx = egui::Context::default();
    let dir = temp_dir(name);
    let made = notes::create(&dir, "Plan", "first words\n", &Author::You, now_ms()).expect("the note is made");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
    wait(&ctx, &mut pane, |p| p.loaded);
    (ctx, dir, pane)
}

fn md_files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(notes::notes_dir(dir))
        .expect("the notes folder")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.ends_with(".md"))
        .collect();
    files.sort();
    files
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
fn closing_while_a_save_runs_saves_under_that_saves_file() {
    let (ctx, dir, mut pane) = open_plan("close-saving");
    pane.insert_text("first ");
    std::thread::sleep(SAVE_AFTER + Duration::from_millis(50));
    pane.poll(&ctx);
    assert!(pane.save.running() || !pane.unsaved(), "the save started");
    pane.insert_text("and later ");
    drop(pane);
    let files = md_files(&dir);
    assert_eq!(files.len(), 1, "{files:?}");
    let text = notes::read(&dir, &files[0]).expect("the file");
    assert!(text.contains("first ") && text.contains("and later "), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_re_read_that_began_before_a_save_is_ignored() {
    let (ctx, dir, mut pane) = open_plan("stale");
    let before = pane.text();
    pane.writes = 3;
    pane.reread.start("test-reread", ctx.clone(), || (2, Reread::Text("older text\n".into(), None)));
    for _ in 0..200 {
        pane.poll(&ctx);
        if !pane.reread.running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!pane.reread.running());
    assert_eq!(pane.text(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crlf_note_opened_and_closed_is_not_written() {
    let ctx = egui::Context::default();
    let dir = temp_dir("crlf");
    let made = notes::create(&dir, "Plan", "", &agent(), now_ms()).expect("the note is made");
    let path = notes::notes_dir(&dir).join(&made.file);
    std::fs::write(&path, "# Plan\r\n\r\n- [ ] one\r\n").expect("crlf text");
    let before = std::fs::metadata(&path).and_then(|m| m.modified()).expect("mtime");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file.clone());
    wait(&ctx, &mut pane, |p| p.loaded);
    assert!(!pane.unsaved());
    pane.start_save(&ctx);
    assert!(!pane.save.running(), "nothing to save");
    drop(pane);
    assert_eq!(std::fs::read_to_string(&path).expect("the file"), "# Plan\r\n\r\n- [ ] one\r\n");
    assert_eq!(std::fs::metadata(&path).and_then(|m| m.modified()).expect("mtime"), before);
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

fn remote_folder() -> Folder {
    let target = crate::remote::SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    Folder::remote(store::Host::ssh(target), PathBuf::from("/home/user/project"))
}

#[test]
fn a_remote_note_that_cant_be_reached_keeps_waiting_and_says_why() {
    let ctx = egui::Context::default();
    let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    wait(&ctx, &mut pane, |p| !p.load.running());
    assert!(!pane.loaded);
    assert!(pane.error.is_some());
    assert!(pane.load_retry_at.is_some());
    pane.insert_text("typed ");
    assert_eq!(pane.early.len(), 1);
    assert!(!pane.unsaved());
    // The text comes in (a later try): what was typed is played into it.
    pane.loaded_from(Ok(("# Plan\n".into(), None)));
    assert!(pane.loaded);
    assert!(pane.error.is_none());
    assert!(pane.early.is_empty());
    assert!(pane.text().contains("typed "), "{:?}", pane.text());
    assert!(pane.unsaved());
}

#[test]
fn text_typed_into_a_pane_that_never_loaded_is_kept_on_close() {
    let ctx = egui::Context::default();
    let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    pane.insert_text("lost? ");
    let close = pane.early_close().expect("something to write");
    assert_eq!(close.text, "lost? ");
    assert!(close.conflict && close.file.is_empty());
    // Keys alone are nothing to keep.
    let mut other = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    assert!(other.key(Key::Enter, Modifiers::NONE));
    assert!(other.early_close().is_none());
    drop(pane);
}

#[test]
fn a_new_link_tries_what_waits_at_once() {
    let ctx = egui::Context::default();
    let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    wait(&ctx, &mut pane, |p| !p.load.running());
    let later = pane.load_retry_at.expect("a retry is waiting");
    assert!(later > Instant::now());
    pane.retry_now();
    assert!(pane.load_retry_at.expect("still due") <= Instant::now());
    // A save waiting after an error.
    pane.loaded_from(Ok(("# Plan\n".into(), None)));
    pane.error = Some("Not connected to example-host: gone".into());
    pane.due_at = Some(Instant::now() + RETRY_AFTER);
    pane.retry_now();
    assert!(pane.due_at.expect("due") <= Instant::now());
}

#[test]
fn copies_of_one_title_never_share_a_file() {
    let dir = temp_dir("same-title");
    let paths: Vec<_> = (0..5).map(|_| write_copy(&dir, "# Plan\nwords\n").expect("a copy")).collect();
    let mut unique = paths.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 5, "{paths:?}");
    // Taking one away leaves the others.
    std::fs::remove_file(&paths[0]).expect("removed");
    assert!(paths[1..].iter().all(|p| p.exists()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_copy_kept_first_goes_once_the_text_is_written() {
    let (folder, copies) = (temp_dir("copy-done"), temp_dir("copy-done-copies"));
    let made = notes::create(&folder, "Plan", "", &Author::You, now_ms()).expect("the note is made");
    let base = notes::read(&folder, &made.file).expect("the file");
    let mut close = Close {
        dir: Folder::local(folder.clone()),
        file: made.file.clone(),
        saved_text: base.clone(),
        saving_text: String::new(),
        text: format!("{base}more\n"),
        conflict: false,
        copy: None,
        make_key: store::make_key(),
    };
    // A local note keeps no copy first: its write is quick and on the frame.
    close.copy_first(Some(&copies));
    assert!(close.copy.is_none());
    // One that has a copy (as a remote one would) loses it once written.
    close.copy = Some(write_copy(&copies, &close.text).expect("a copy"));
    let copy = close.copy.clone().expect("a copy");
    close.write_in(None, Some(&copies));
    assert!(!copy.exists(), "the copy went");
    assert!(notes::read(&folder, &made.file).expect("the file").ends_with("more\n"));
    assert!(take_close_reports().is_empty());
    let _ = std::fs::remove_dir_all(&folder);
    let _ = std::fs::remove_dir_all(&copies);
}

#[test]
fn a_close_that_cant_write_keeps_a_local_copy_and_says_so() {
    let dir = temp_dir("copies");
    let mut close = Close {
        dir: remote_folder(),
        file: String::new(),
        saved_text: String::new(),
        saving_text: String::new(),
        text: "# Plan\nwords\n".into(),
        conflict: true,
        copy: None,
        make_key: store::make_key(),
    };
    // The copy is kept before the host is tried (quitting may not wait for it)...
    close.copy_first(Some(&dir));
    let listed = || std::fs::read_dir(&dir).expect("the copies folder").map(|e| e.expect("entry").path()).collect::<Vec<_>>();
    assert_eq!(listed().len(), 1, "kept first");
    // ...and stays, the only one, when the host can't take the text.
    close.write_in(None, Some(&dir));
    let files = listed();
    assert_eq!(files.len(), 1);
    assert!(files[0].file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("plan-") && n.ends_with(".md")));
    assert_eq!(std::fs::read_to_string(&files[0]).expect("the copy"), "# Plan\nwords\n");
    let reports = take_close_reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(reports[0].contains("\u{201c}Plan\u{201d}") && reports[0].contains(&files[0].display().to_string()), "{reports:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_local_note_that_cant_be_read_opens_empty_and_says_why() {
    let ctx = egui::Context::default();
    let dir = temp_dir("unreadable");
    let made = notes::create(&dir, "Plan", "body\n", &Author::You, now_ms()).expect("the note is made");
    std::fs::write(notes::notes_dir(&dir).join(&made.file), [0xff, 0xfe, 0xfd]).expect("bad bytes");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
    wait(&ctx, &mut pane, |p| p.loaded);
    assert!(pane.text().is_empty());
    assert!(pane.error.is_some());
    assert!(pane.load_retry_at.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_passing_local_read_error_is_tried_again() {
    let ctx = egui::Context::default();
    let dir = temp_dir("passing");
    let mut pane = NotePane::blank(&ctx, Folder::local(dir.clone()), "plan.md".into());
    pane.take_loaded(Err(io::Error::new(io::ErrorKind::Interrupted, "interrupted")));
    assert!(!pane.loaded, "not opened empty for good");
    assert!(pane.error.is_some() && pane.load_retry_at.is_some());
    pane.insert_text("kept ");
    pane.loaded_from(Ok(("# Plan\n".into(), None)));
    assert!(pane.loaded && pane.error.is_none());
    assert!(pane.text().contains("kept "));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn finish_closes_waits_for_the_threads_but_not_forever() {
    spawn_close(Folder::local(PathBuf::from("/tmp/demo")), || std::thread::sleep(Duration::from_millis(100)));
    let start = Instant::now();
    finish_closes(Duration::from_secs(2));
    assert!(start.elapsed() >= Duration::from_millis(90) && start.elapsed() < Duration::from_secs(2));
    assert!(CLOSES.lock().unwrap().is_empty());
    spawn_close(Folder::local(PathBuf::from("/tmp/demo")), || std::thread::sleep(Duration::from_secs(5)));
    let start = Instant::now();
    finish_closes(Duration::from_millis(100));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn a_missing_note_still_opens_empty() {
    let ctx = egui::Context::default();
    let dir = temp_dir("missing");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), "nothing.md".into());
    wait(&ctx, &mut pane, |p| p.loaded);
    assert!(pane.error.is_none());
    assert!(pane.text().is_empty());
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
fn closing_a_remote_note_doesnt_wait_on_the_frame() {
    let ctx = egui::Context::default();
    let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    pane.loaded_from(Ok(("# Plan\n".into(), None)));
    pane.insert_text("typed ");
    let start = Instant::now();
    drop(pane);
    assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
}

#[test]
fn typing_before_the_text_is_in_is_kept() {
    let ctx = egui::Context::default();
    let dir = temp_dir("early");
    let made = notes::create(&dir, "Plan", "body\n", &Author::You, now_ms()).expect("the note is made");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
    pane.insert_text("early ");
    assert!(pane.key(Key::Enter, Modifiers::NONE));
    wait(&ctx, &mut pane, |p| p.loaded);
    let text = pane.text();
    assert!(text.contains("early ") && text.contains("# Plan") && text.contains("body"), "{text:?}");
    assert!(pane.unsaved());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_close_after_a_renaming_save_writes_to_the_new_name() {
    let dir = temp_dir("close-chain");
    let made = notes::create(&dir, "Plan", "", &Author::You, now_ms()).expect("the note is made");
    let read = notes::read(&dir, &made.file).expect("the file");
    // The running save renamed the note; the close's write comes after it.
    let saving = "# Better plan\n".to_string();
    let Saved::Written(renamed) = notes::save_over(&dir, &made.file, &read, &saving, &Author::You, now_ms()).expect("saved") else {
        panic!("a conflict")
    };
    let close = Close {
        dir: Folder::local(dir.clone()),
        file: made.file.clone(),
        saved_text: read,
        saving_text: saving.clone(),
        text: "# Better plan\nmore\n".into(),
        conflict: false,
        copy: None,
        make_key: store::make_key(),
    };
    close.write(Some(Ok(Done::Written(renamed.clone(), saving))));
    assert_eq!(md_files(&dir), [renamed.file.clone()], "no copy, no second note");
    assert_eq!(notes::read(&dir, &renamed.file).expect("the file"), "# Better plan\nmore\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pane_is_its_note_under_every_name_its_file_had() {
    let (ctx, dir, mut pane) = open_plan("is-note");
    let folder = Folder::local(dir.clone());
    let first = pane.file().to_string();
    assert!(pane.shows(&folder, &first) && !pane.showed(&folder, &first));
    assert!(!pane.shows(&folder, "other.md") && !pane.showed(&folder, "other.md"));
    assert!(!pane.shows(&folder, ""), "a note being made is no file");
    assert!(!pane.shows(&Folder::local(dir.join("elsewhere")), &first), "another folder");
    assert!(!pane.shows(&remote_folder(), &first), "another machine");

    // A save under a new title renames the file: the old name is a former one.
    pane.editor.set_text("# Better plan\nfirst words\n");
    pane.note_changes();
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| p.file() != first && !p.save.running());
    let renamed = pane.file().to_string();
    assert!(pane.shows(&folder, &renamed));
    assert!(!pane.shows(&folder, &first) && pane.showed(&folder, &first), "the old name still finds it");
    assert!(!pane.showed(&Folder::local(dir.join("elsewhere")), &first));

    // Once another note has that name, it's that note's.
    pane.forget_names(|f| f == first);
    assert!(!pane.showed(&folder, &first));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_remote_pane_is_its_note_however_its_host_is_reached() {
    let ctx = egui::Context::default();
    let pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    let mut other = remote_folder();
    if let crate::project_notes::store::Place::Host(h) = &mut other.place {
        h.direct = None;
    }
    assert!(pane.shows(&other, "plan.md"));
    let elsewhere = crate::remote::SshTarget { opts: vec![], destination: "other-host.invalid".into() };
    assert!(!pane.shows(&Folder::remote(store::Host::ssh(elsewhere), PathBuf::from("/home/user/project")), "plan.md"));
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

/// A pane closed just before the delete is still writing: the delete waits for it. Done
/// first, that write would find the file gone and make the note again.
#[test]
fn a_delete_waits_for_a_closed_panes_last_write() {
    let (ctx, dir, pane) = open_plan("delete-closing");
    let folder = Folder::local(dir.clone());
    let file = pane.file.clone();
    let close = Close {
        dir: folder.clone(),
        file: file.clone(),
        saved_text: pane.saved_text.clone(),
        saving_text: String::new(),
        text: "# Plan\ntyped before closing\n".into(),
        conflict: false,
        copy: None,
        make_key: store::make_key(),
    };
    drop(pane);
    spawn_close(folder.clone(), move || {
        std::thread::sleep(Duration::from_millis(300));
        close.write(None);
    });
    let which = Identity::of(&notes::list(&dir).expect("listed")[0]);
    let mut library = crate::project_notes::library::Library::new();
    library.delete(&ctx, folder, file, which, Vec::new(), Vec::new());
    let deadline = Instant::now() + Duration::from_secs(10);
    let done = loop {
        if let Some(done) = library.poll_deleted().pop() {
            break done;
        }
        assert!(Instant::now() < deadline, "never deleted");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(done.result.is_ok(), "{:?}", done.result);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(md_files(&dir), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The save is running and hasn't written when the delete comes: the delete waits for
/// it. Done first, the save would find the file gone and make the note again.
#[test]
fn a_delete_waits_for_the_running_save() {
    let (ctx, dir, mut pane) = open_plan("delete-slow-save");
    let folder = Folder::local(dir.clone());
    let (file, base, at) = (pane.file.clone(), pane.saved_text.clone(), folder.clone());
    pane.save.start("nex-test-save", ctx.clone(), move || {
        std::thread::sleep(Duration::from_millis(300));
        save_job(&at, &file, None, &base, "# Plan\nmore\n", &store::make_key())
    });
    let file = pane.file.clone();
    let mut library = crate::project_notes::library::Library::new();
    let which = Identity::of(&notes::list(&dir).expect("listed")[0]);
    library.delete(&ctx, folder, file, which, vec![pane.doom()], Vec::new());
    drop(pane);
    let deadline = Instant::now() + Duration::from_secs(10);
    let done = loop {
        if let Some(done) = library.poll_deleted().pop() {
            break done;
        }
        assert!(Instant::now() < deadline, "never deleted");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(done.result.is_ok(), "{:?}", done.result);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(md_files(&dir), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}
