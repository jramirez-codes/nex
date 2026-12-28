//! A tool that writes by truncating first leaves the file empty for a moment: it is looked at
//! once more before that is taken for a change.

use super::*;

const THEIRS: &str = "# Plan\n\nfirst words\ntheirs\n";
const BOTH: &str = "# Plan\n\nfirst words mine\ntheirs\n";

/// Write the file as a tool does that knows nothing of nex.
fn tool_writes(dir: &Path, text: &str) {
    std::fs::write(notes::notes_dir(dir).join("plan.md"), text).expect("the tool's write");
}

fn on_disk(dir: &Path) -> String {
    notes::read(dir, "plan.md").expect("the file")
}

fn look(ctx: &egui::Context, pane: &mut NotePane) {
    pane.read_at = Instant::now().checked_sub(Duration::from_secs(10)).expect("a time before now");
    pane.refresh_if_stale();
    assert!(pane.reread.running());
    wait(ctx, pane, |p| !p.reread.running());
}

/// Hold the second look back while `held` runs, then have it at once.
fn before_the_second_look(pane: &mut NotePane, held: impl FnOnce(&mut NotePane)) {
    assert!(pane.emptied.is_some(), "waiting for a second look");
    pane.emptied = Some(Instant::now() + Duration::from_secs(60));
    held(pane);
    pane.emptied = Some(Instant::now());
}

fn assert_waits_unsaved(ctx: &egui::Context, dir: &Path, pane: &mut NotePane) {
    before_the_second_look(pane, |pane| {
        pane.due_at = Some(Instant::now());
        for _ in 0..10 {
            pane.poll(ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(pane.unsaved() && !pane.save.running());
        assert!(pane.notice().is_none());
        assert_eq!(pane.refused, 0);
        assert_eq!(on_disk(dir), "", "nex wrote nothing");
    });
}

#[test]
fn a_file_truncated_then_written_is_merged_with_what_it_then_holds() {
    let (ctx, dir, mut pane) = open_plan("emptied-reread");
    type_at_end(&mut pane, 2, " mine");
    tool_writes(&dir, "");
    look(&ctx, &mut pane);
    assert_eq!(pane.text(), "# Plan\n\nfirst words mine\n");
    assert_waits_unsaved(&ctx, &dir, &mut pane);
    tool_writes(&dir, THEIRS);
    wait(&ctx, &mut pane, |p| !p.unsaved() && p.emptied.is_none());
    assert_eq!(pane.text(), BOTH);
    assert_eq!(on_disk(&dir), BOTH);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_refused_by_an_emptied_file_waits_too() {
    let (ctx, dir, mut pane) = open_plan("emptied-save");
    type_at_end(&mut pane, 2, " mine");
    tool_writes(&dir, "");
    pane.due_at = Some(Instant::now());
    pane.poll(&ctx);
    wait(&ctx, &mut pane, |p| !p.save.running());
    assert_waits_unsaved(&ctx, &dir, &mut pane);
    tool_writes(&dir, THEIRS);
    wait(&ctx, &mut pane, |p| !p.unsaved() && p.emptied.is_none());
    assert_eq!(pane.text(), BOTH);
    assert_eq!(on_disk(&dir), BOTH);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_emptied_for_good_is_a_change_like_any_other() {
    let (ctx, dir, mut pane) = open_plan("emptied-for-good");
    tool_writes(&dir, "\n  \n");
    look(&ctx, &mut pane);
    assert_eq!(pane.text(), "# Plan\n\nfirst words\n", "not at once");
    wait(&ctx, &mut pane, |p| p.emptied.is_none());
    assert_eq!(pane.text(), "\n  \n");
    assert!(!pane.unsaved());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_was_typed_stays_when_the_file_stays_empty() {
    let (ctx, dir, mut pane) = open_plan("emptied-typed");
    type_at_end(&mut pane, 2, " mine");
    tool_writes(&dir, "");
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| !p.unsaved() && p.emptied.is_none());
    assert!(pane.text().contains("first words mine"), "{}", pane.text());
    assert_eq!(on_disk(&dir), pane.text());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Close a pane with unsaved text over an emptied file, a save running or not; the tool then
/// writes `then`, if anything. What the file holds in the end.
fn closed_over_an_emptied_file(name: &str, saving: bool, then: Option<&str>) -> String {
    let (ctx, dir, mut pane) = open_plan(name);
    type_at_end(&mut pane, 2, " mine");
    tool_writes(&dir, "");
    if saving {
        pane.due_at = Some(Instant::now());
        pane.poll(&ctx);
    }
    let folder = pane.folder().clone();
    drop(pane);
    if let Some(then) = then {
        tool_writes(&dir, then);
    }
    assert!(wait_closes(&folder, Duration::from_secs(10)));
    assert_eq!(md_files(&dir), ["plan.md"]);
    let text = on_disk(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    text
}

#[test]
fn a_close_looks_at_an_emptied_file_again() {
    assert_eq!(closed_over_an_emptied_file("emptied-close", false, Some(THEIRS)), BOTH);
    assert_eq!(closed_over_an_emptied_file("emptied-close-saving", true, Some(THEIRS)), BOTH);
    let kept = closed_over_an_emptied_file("emptied-close-for-good", false, None);
    assert!(kept.contains("first words mine"), "{kept}");
}

#[cfg(unix)]
#[test]
fn a_host_whose_file_is_emptied_for_a_moment_is_read_again() {
    use crate::project_notes::store::fake_ssh::FakeSsh;
    use nex_host::proto::Response;
    // Only this folder's requests are answered: other tests' `ssh` runs may land here.
    let script = "read -r line\ncase \"$line\" in *truncating*) ;; *) exit 255;; esac\n\
        printf '%s\\n' \"$line\" >> \"$here/log\"\ncase \"$line\" in\n\
        *note_read*) if [ -f \"$here/refused\" ]; then cat \"$here/theirs\"; else cat \"$here/read\"; fi;;\n\
        *note_save*) if [ -f \"$here/refused\" ]; then cat \"$here/written\"; else : > \"$here/refused\"; cat \"$here/emptied\"; fi;;\n\
        *) exit 255;;\nesac\n";
    let ssh = FakeSsh::new("emptied-host", script);
    let note = Note {
        file: "plan.md".into(),
        title: "Plan".into(),
        started_by: Some(Author::You),
        started_at: 5,
        edited_by: None,
        edited_at: 6,
        checked: 0,
        boxes: 0,
        fresh: Vec::new(),
    };
    let answer = |name: &str, r: Response| std::fs::write(ssh.root.join(name), format!("{}\n", serde_json::to_string(&r).unwrap())).unwrap();
    let text = |t: &str| Response { ok: true, text: Some(t.into()), note: Some(note.clone()), ..Response::default() };
    answer("read", text("# Plan\n\nfirst words\n"));
    answer("theirs", text(THEIRS));
    answer("emptied", Response { changed: true, ..text("") });
    answer("written", Response { ok: true, note: Some(note.clone()), ..Response::default() });
    let target = crate::remote::SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(store::Host::ssh(target), PathBuf::from("/home/user/truncating"));
    let last_save = || {
        let sent = std::fs::read_to_string(&ssh.log).unwrap();
        let line = sent.lines().rfind(|l| l.contains("note_save")).expect("a save").to_string();
        serde_json::from_str::<serde_json::Value>(&line).unwrap()
    };

    let ctx = egui::Context::default();
    let mut pane = NotePane::open(&ctx, folder.clone(), "plan.md".into());
    wait(&ctx, &mut pane, |p| p.loaded);
    type_at_end(&mut pane, 2, " mine");
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| !p.unsaved());
    assert_eq!(pane.text(), BOTH);
    assert_eq!((&last_save()["base"], &last_save()["text"]), (&THEIRS.into(), &BOTH.into()));
    drop(pane);

    // And a close: its first write is refused by the emptied file.
    std::fs::remove_file(ssh.root.join("refused")).unwrap();
    let copies = temp_dir("emptied-host-copies");
    close_of(folder, "plan.md", "# Plan\n\nfirst words\n", "# Plan\n\nfirst words mine\n").write_in(None, Some(&copies));
    assert_eq!((&last_save()["base"], &last_save()["text"]), (&THEIRS.into(), &BOTH.into()));
    assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&copies);
}

/// The file of an open pane is gone, and the save of its blanked text made the note again,
/// its answer lost. The made note, and the pane, which has `hello` typed since.
fn blank_note_remade_unanswered(name: &str) -> (egui::Context, PathBuf, NotePane, Note) {
    let (ctx, dir, mut pane) = open_plan(name);
    std::fs::remove_file(notes::notes_dir(&dir).join(pane.file())).expect("the file goes");
    pane.editor.set_text("");
    let (made, _) = store::remake(pane.folder(), "", &pane.remake_key).expect("made");
    pane.saving_text = String::new();
    assert!(pane.saved(Err(io::Error::from(io::ErrorKind::NotConnected))).is_none());
    pane.editor.set_text("hello");
    (ctx, dir, pane, made)
}

#[test]
fn a_blank_note_of_my_own_earlier_try_takes_nothing_typed_since() {
    let (ctx, dir, mut pane, _) = blank_note_remade_unanswered("emptied-remade");
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| !p.unsaved() && p.emptied.is_none());
    assert_eq!(pane.text(), "hello");
    assert_eq!(notes::read(&dir, pane.file()).expect("the file"), "hello");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_close_on_a_blank_note_of_my_own_writes_the_text_before_the_copy_goes() {
    let (_ctx, dir, pane, made) = blank_note_remade_unanswered("emptied-remade-close");
    let mut close = close_of(pane.folder().clone(), "plan.md", "# Plan\n\nfirst words\n", "hello");
    close.saving_text = "hello".into();
    close.tried = vec![String::new()];
    let copies = temp_dir("emptied-remade-close-copies");
    let copy = write_copy(&copies, "hello").expect("a copy");
    close.copy = Some(copy.clone());
    let disk = notes::read(&dir, &made.file).expect("the made note");
    close.write_in(Some(Ok(Done::Recreated(made.clone(), disk))), Some(&copies));
    assert_eq!(notes::read(&dir, &made.file).expect("the file"), "hello");
    assert!(!copy.exists());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&copies);
}

#[test]
fn a_remade_note_found_blank_with_no_blank_try_is_waited_for() {
    let (_ctx, dir, mut pane) = open_plan("emptied-remade-waits");
    type_at_end(&mut pane, 2, " mine");
    pane.saving_text = pane.text();
    let note = pane.note.clone().expect("a note");
    pane.saved(Ok(Done::Recreated(note, String::new())));
    assert!(pane.emptied.is_some());
    assert_eq!(pane.text(), "# Plan\n\nfirst words mine\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_close_that_cant_look_at_a_blank_note_keeps_the_copy() {
    let _ssh = crate::project_notes::store::fake_ssh::FakeSsh::new("emptied-remade-offline", "exit 255\n");
    let copies = temp_dir("emptied-remade-offline-copies");
    let mut close = close_of(remote_folder(), "plan.md", "# Plan\n", "hello");
    close.saving_text = "hello".into();
    close.tried = vec![String::new()];
    close.copy_first(Some(&copies));
    let note = Note {
        file: "plan-2.md".into(),
        title: "Plan".into(),
        started_by: Some(Author::You),
        started_at: 5,
        edited_by: None,
        edited_at: 6,
        checked: 0,
        boxes: 0,
        fresh: Vec::new(),
    };
    close.write_in(Some(Ok(Done::Recreated(note, String::new()))), Some(&copies));
    let kept: Vec<_> = std::fs::read_dir(&copies).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
    assert_eq!(kept, ["hello"]);
    // The reports are the whole process's: only those naming this folder are this close's.
    let mine = copies.display().to_string();
    assert_eq!(take_close_reports().iter().filter(|r| r.contains(&mine)).count(), 1);
    let _ = std::fs::remove_dir_all(&copies);
}
