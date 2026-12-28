//! Getting a note's text in: a new note, the first read and its failures, re-reads, and what is
//! typed before the text is there.

use super::*;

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

/// The editor's command key: Ctrl, Cmd on macOS.
const COMMAND: Modifiers = match crate::platform::SHORTCUTS {
    crate::platform::ShortcutStyle::Ctrl => Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    crate::platform::ShortcutStyle::Cmd => Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE },
};

#[test]
fn escape_closes_a_search_opened_before_the_text_is_in() {
    let ctx = egui::Context::default();
    let dir = temp_dir("early-find");
    let made = notes::create(&dir, "Plan", "body\n", &Author::You, now_ms()).expect("the note is made");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
    assert!(!pane.key(Key::Escape, Modifiers::NONE), "nothing to close");
    assert!(pane.key(Key::F, COMMAND));
    assert!(pane.finding());
    pane.insert_text("query");
    assert!(pane.key(Key::Escape, Modifiers::NONE));
    assert!(!pane.finding());
    assert!(!pane.key(Key::Escape, Modifiers::NONE));
    pane.insert_text("late ");
    assert_eq!(pane.early_text().as_deref(), Some("late "));
    wait(&ctx, &mut pane, |p| p.loaded);
    let text = pane.text();
    assert!(text.contains("late ") && !text.contains("query") && text.contains("body"), "{text:?}");
    assert!(!pane.finding());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_that_opened_unreadable_shows_its_text_once_it_can_be_read() {
    let ctx = egui::Context::default();
    let dir = temp_dir("unreadable-fixed");
    let made = notes::create(&dir, "Plan", "", &Author::You, now_ms()).expect("the note is made");
    let path = notes::notes_dir(&dir).join(&made.file);
    std::fs::write(&path, [0xff, 0xfe]).expect("not UTF-8");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
    wait(&ctx, &mut pane, |p| p.loaded);
    assert!(pane.error.is_some());
    std::fs::write(&path, "# Plan\nfixed\n").expect("fixed");
    pane.read_at = Instant::now().checked_sub(Duration::from_secs(10)).expect("a time before now");
    pane.refresh_if_stale();
    wait(&ctx, &mut pane, |p| !p.reread.running());
    assert_eq!(pane.text(), "# Plan\nfixed\n");
    let _ = std::fs::remove_dir_all(&dir);
}
