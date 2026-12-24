//! Closing a pane: the last write, the copies kept on this machine, and the close threads.

use super::*;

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

/// `ssh` (found through `PATH`) and the close reports are the whole process's, and `cargo test`
/// runs the tests in one: tests that close a remote note or read the reports take turns, with an
/// `ssh` that fails at once.
#[cfg(unix)]
fn alone(name: &str) -> crate::project_notes::store::fake_ssh::FakeSsh {
    crate::project_notes::store::fake_ssh::FakeSsh::new(name, "exit 255\n")
}
#[cfg(not(unix))]
fn alone(_: &str) -> std::sync::MutexGuard<'static, ()> {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[test]
fn text_typed_into_a_pane_that_never_loaded_is_kept_on_close() {
    let _alone = alone("never-loaded");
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
    let _alone = alone("copy-done");
    let (folder, copies) = (temp_dir("copy-done"), temp_dir("copy-done-copies"));
    let made = notes::create(&folder, "Plan", "", &Author::You, now_ms()).expect("the note is made");
    let base = notes::read(&folder, &made.file).expect("the file");
    let mut close = close_of(Folder::local(folder.clone()), &made.file, &base, &format!("{base}more\n"));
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
    let _alone = alone("cant-write");
    let dir = temp_dir("copies");
    let mut close = close_of(remote_folder(), "", "", "# Plan\nwords\n");
    close.conflict = true;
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

/// `finish_closes` waits for every close thread of the process, and `cargo test` runs the tests in
/// one: those that time it take turns.
static QUITS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn finish_closes_waits_for_the_threads_but_not_forever() {
    let _alone = QUITS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    spawn_close(Folder::local(PathBuf::from("/tmp/demo")), || std::thread::sleep(Duration::from_millis(100)));
    let start = Instant::now();
    finish_closes(Duration::from_secs(2));
    assert!(start.elapsed() >= Duration::from_millis(90) && start.elapsed() < Duration::from_secs(2));
    assert!(CLOSES.lock().unwrap().is_empty());
    spawn_close(Folder::local(PathBuf::from("/tmp/demo")), || std::thread::sleep(Duration::from_millis(1500)));
    let start = Instant::now();
    finish_closes(Duration::from_millis(100));
    assert!(start.elapsed() < Duration::from_secs(1));
}

#[test]
fn closing_a_remote_note_doesnt_wait_on_the_frame() {
    let _alone = alone("remote-close");
    let ctx = egui::Context::default();
    let mut pane = NotePane::open(&ctx, remote_folder(), "plan.md".into());
    pane.loaded_from(Ok(("# Plan\n".into(), None)));
    pane.insert_text("typed ");
    let start = Instant::now();
    drop(pane);
    assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
    // Its close runs on: it ends, and its report goes, before the next test's turn.
    assert!(wait_closes(&remote_folder(), Duration::from_secs(10)));
    drop(take_close_reports());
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
    let mut close = close_of(Folder::local(dir.clone()), &made.file, &read, "# Better plan\nmore\n");
    close.saving_text = saving.clone();
    close.write(Some(Ok(Done::Written(renamed.clone(), saving))));
    assert_eq!(md_files(&dir), [renamed.file.clone()], "no copy, no second note");
    assert_eq!(notes::read(&dir, &renamed.file).expect("the file"), "# Better plan\nmore\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_report_of_what_was_read_holds_up_a_quit_for_a_moment_and_a_delete_not_at_all() {
    let _alone = QUITS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    spawn_report(|| std::thread::sleep(Duration::from_secs(8)));
    let start = Instant::now();
    assert!(wait_closes(&Folder::local(PathBuf::from("/tmp/demo-report")), Duration::from_secs(5)));
    assert!(start.elapsed() < Duration::from_millis(500));
    finish_closes(Duration::from_secs(10));
    assert!(start.elapsed() >= Duration::from_secs(1) && start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}

/// The note was renamed on its host, and the connection drops as the close looks for it or
/// writes there: the text may have landed, so it is kept in a copy, not made a second note.
#[cfg(unix)]
#[test]
fn a_connection_lost_while_following_a_renamed_note_makes_no_second_one() {
    use crate::project_notes::store::fake_ssh::FakeSsh;
    use nex_host::proto::{NoteFolder, Response};
    // The first save finds no file; the next one, and a read after it, get no answer.
    let script = "read -r line\necho \"$line\" >> \"$here/log\"\ncase \"$line\" in\n\
        *note_save*) [ -f \"$here/tried\" ] && : > \"$here/lost\" && exit 255; : > \"$here/tried\"; cat \"$here/gone\";;\n\
        *note_list*) [ -f \"$here/no-list\" ] && exit 255; cat \"$here/list\";;\n\
        *note_read*) [ -f \"$here/lost\" ] && exit 255; cat \"$here/read\";;\n\
        *) cat \"$here/made\";;\nesac\n";
    for lost_at in ["list", "save"] {
        let ssh = FakeSsh::new(&format!("close-{lost_at}"), script);
        let copies = temp_dir(&format!("close-{lost_at}-copies"));
        let note = |file: &str| Note { file: file.into(), title: "Plan".into(), ..renamed_note() };
        let answer = |name: &str, r: Response| std::fs::write(ssh.root.join(name), format!("{}\n", serde_json::to_string(&r).unwrap())).unwrap();
        let folders = vec![NoteFolder { dir: "/home/user/project".into(), notes: vec![note("better.md")], error: None }];
        answer("gone", Response::error("no such note: plan.md"));
        answer("list", Response { ok: true, folders: Some(folders), ..Response::default() });
        answer("read", Response { ok: true, text: Some("# Plan\n".into()), note: Some(note("better.md")), ..Response::default() });
        answer("made", Response { ok: true, note: Some(note("plan-2.md")), ..Response::default() });
        if lost_at == "list" {
            std::fs::write(ssh.root.join("no-list"), "").unwrap();
        }
        let mut close = close_of(remote_folder(), "plan.md", "# Plan\n", "# Plan\ntyped\n");
        close.note = Some(note("plan.md"));
        close.write_in(None, Some(&copies));
        let sent = std::fs::read_to_string(&ssh.log).unwrap();
        assert!(!sent.contains("note_make"), "{lost_at}: {sent}");
        assert_eq!(sent.matches("note_save").count(), if lost_at == "list" { 1 } else { 2 }, "{lost_at}: {sent}");
        let kept: Vec<_> = std::fs::read_dir(&copies).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        assert_eq!(kept, ["# Plan\ntyped\n"], "{lost_at}");
        assert_eq!(take_close_reports().len(), 1, "{lost_at}");
        let _ = std::fs::remove_dir_all(&copies);
    }
}

#[cfg(unix)]
fn renamed_note() -> Note {
    Note {
        file: String::new(),
        title: String::new(),
        started_by: Some(Author::You),
        started_at: 5,
        edited_by: None,
        edited_at: 6,
        checked: 0,
        boxes: 0,
        fresh: Vec::new(),
    }
}
