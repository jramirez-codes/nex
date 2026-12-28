//! Closing a pane whose note changed outside nex: the text is merged and written, and only a
//! file that keeps changing gets a copy beside it.

use super::*;

use crate::project_notes::pane::close::Put;

fn type_at_end(pane: &mut NotePane, line: usize, words: &str) {
    pane.editor.set_caret(line, usize::MAX);
    pane.editor.insert_text(words);
    pane.note_changes();
}

/// The one note in `dir`, which must be the only one.
fn only_note(dir: &Path) -> String {
    let files = md_files(dir);
    assert_eq!(files.len(), 1, "{files:?}");
    notes::read(dir, &files[0]).expect("the file")
}

fn agent_writes(dir: &Path, text: &str) {
    notes::save(dir, "plan.md", text, &agent(), now_ms()).expect("the agent's edit");
}

#[test]
fn closing_merges_what_an_agent_wrote() {
    let (_ctx, dir, mut pane) = open_plan("close-merge");
    agent_writes(&dir, "# Plan\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 2, " mine");
    drop(pane);
    let text = only_note(&dir);
    assert_eq!(text, "# Plan\n\nfirst words mine\nagent line\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_while_a_save_is_refused_merges() {
    let (ctx, dir, mut pane) = open_plan("close-merge-running");
    agent_writes(&dir, "# Plan\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 2, " one");
    pane.due_at = Some(Instant::now());
    pane.poll(&ctx);
    type_at_end(&mut pane, 2, " two");
    drop(pane);
    assert_eq!(only_note(&dir), "# Plan\n\nfirst words one two\nagent line\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_a_renamed_note_merges_under_its_new_name() {
    let (_ctx, dir, mut pane) = open_plan("close-merge-renamed");
    agent_writes(&dir, "# Plan B\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 2, " mine");
    drop(pane);
    assert_eq!(md_files(&dir), ["plan-b.md"]);
    assert_eq!(only_note(&dir), "# Plan B\n\nfirst words mine\nagent line\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_while_a_save_finds_the_note_renamed_merges() {
    let (ctx, dir, mut pane) = open_plan("close-merge-moved");
    agent_writes(&dir, "# Plan B\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 2, " mine");
    pane.due_at = Some(Instant::now());
    pane.poll(&ctx);
    drop(pane);
    assert_eq!(only_note(&dir), "# Plan B\n\nfirst words mine\nagent line\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_refusal_is_merged_before_the_next_try() {
    let mut close = close_of(Folder::local(temp_dir("close-put-merged")), "plan.md", "# Plan\n", "# Plan\ntyped\n");
    let mut tries = 0;
    let put = close.put_merged(|close| {
        tries += 1;
        Put::Changed(format!("{}theirs {tries}\n", close.saved_text))
    });
    assert!(matches!(put, Put::Changed(_)));
    assert_eq!(tries, 8);
    for word in ["typed", "theirs 1", "theirs 8"] {
        assert!(close.text.contains(word), "{word}: {}", close.text);
    }
}

#[test]
fn nothing_is_written_when_the_file_holds_the_text_already() {
    let mut close = close_of(Folder::local(temp_dir("close-same")), "plan.md", "# Plan\n", "# Plan\ntyped\n");
    let put = close.put_merged(|_| Put::Changed("# Plan\ntyped\n".into()));
    assert!(matches!(put, Put::Written));
}

/// What needs the fake `ssh`.
#[cfg(unix)]
mod remote {
    use super::*;
    use crate::project_notes::store::fake_ssh::FakeSsh;
    use nex_host::proto::Response;

    /// A fake host whose note changes before each of the first `refusals` saves. What it is sent
    /// is logged. (`$((…))`: macOS pads what `wc` counts with blanks.)
    fn changing_host(name: &str, refusals: usize) -> FakeSsh {
        let script = format!(
            "read -r line\nprintf '%s\\n' \"$line\" >> \"$here/log\"\ncase \"$line\" in\n\
            *note_save*) echo x >> \"$here/saves\"; n=$(($(wc -l < \"$here/saves\")));\n\
            if [ $n -le {refusals} ]; then sed \"s/NUMBER/$n/\" \"$here/changed\"; else cat \"$here/written\"; fi;;\n\
            *note_make*) cat \"$here/written\";;\n\
            *) exit 255;;\nesac\n"
        );
        let ssh = FakeSsh::new(name, &script);
        let note = Note { file: "plan.md".into(), title: "Plan".into(), ..a_note() };
        let answer = |name: &str, r: Response| std::fs::write(ssh.root.join(name), format!("{}\n", serde_json::to_string(&r).unwrap())).unwrap();
        let changed =
            Response { ok: true, changed: true, text: Some("# Plan\ntheirs NUMBER\n".into()), note: Some(note.clone()), ..Response::default() };
        answer("changed", changed);
        answer("written", Response { ok: true, note: Some(note), ..Response::default() });
        ssh
    }

    fn a_note() -> Note {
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

    #[test]
    fn a_remote_close_that_is_refused_once_merges_and_writes() {
        let ssh = changing_host("close-refused-once", 1);
        let copies = temp_dir("close-refused-once-copies");
        close_of(remote_folder(), "plan.md", "# Plan\n", "# Plan\ntyped\n").write_in(None, Some(&copies));
        let sent = std::fs::read_to_string(&ssh.log).unwrap();
        assert_eq!(sent.matches("note_save").count(), 2, "{sent}");
        assert!(!sent.contains("note_make"), "{sent}");
        let last = sent.lines().rfind(|l| l.contains("note_save")).expect("a save");
        assert!(last.contains("typed") && last.contains("theirs 1"), "{last}");
        assert_eq!(std::fs::read_dir(&copies).unwrap().count(), 0);
        assert!(take_close_reports().is_empty());
        let _ = std::fs::remove_dir_all(&copies);
    }

    #[test]
    fn a_file_that_keeps_changing_gets_a_copy_with_all_the_text() {
        let ssh = changing_host("close-keeps-changing", 99);
        let copies = temp_dir("close-keeps-changing-copies");
        close_of(remote_folder(), "plan.md", "# Plan\n", "# Plan\ntyped\n").write_in(None, Some(&copies));
        let sent = std::fs::read_to_string(&ssh.log).unwrap();
        assert_eq!(sent.matches("note_save").count(), 8, "{sent}");
        let made = sent.lines().find(|l| l.contains("note_make")).expect("a copy is made");
        assert!(made.contains("(your copy)") && made.contains("typed") && made.contains("theirs 8"), "{made}");
        let _ = std::fs::remove_dir_all(&copies);
    }

    #[test]
    fn a_close_whose_remade_note_is_older_keeps_the_copy_until_written() {
        let _ssh = FakeSsh::new("close-remade-offline", "exit 255\n");
        let copies = temp_dir("close-remade-offline-copies");
        let mut close = close_of(remote_folder(), "plan.md", "# Plan\n", "# Plan\none\ntwo\n");
        close.saving_text = "# Plan\none\ntwo\n".into();
        close.copy_first(Some(&copies));
        let note = Note { file: "plan-2.md".into(), title: "Plan".into(), ..a_note() };
        close.tried = vec!["# Plan\none\n".into()];
        close.write_in(Some(Ok(Done::Recreated(note, "# Plan\none\n".into()))), Some(&copies));
        let kept: Vec<_> = std::fs::read_dir(&copies).unwrap().map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap()).collect();
        assert_eq!(kept, ["# Plan\none\ntwo\n"]);
        assert_eq!(take_close_reports().len(), 1);
        let _ = std::fs::remove_dir_all(&copies);
    }

    #[test]
    fn an_open_pane_on_a_host_merges_and_saves_over_what_it_found() {
        // Only this folder's requests are answered: other tests' `ssh` runs may land here.
        let script = "read -r line\ncase \"$line\" in *merging*) ;; *) exit 255;; esac\n\
            printf '%s\\n' \"$line\" >> \"$here/log\"\ncase \"$line\" in\n\
            *note_read*) cat \"$here/read\";;\n\
            *note_save*) if [ -f \"$here/refused\" ]; then cat \"$here/written\"; else : > \"$here/refused\"; cat \"$here/changed\"; fi;;\n\
            *) exit 255;;\nesac\n";
        let ssh = FakeSsh::new("open-pane-merges", script);
        let note = Note { file: "plan.md".into(), title: "Plan".into(), ..a_note() };
        let answer = |name: &str, r: Response| std::fs::write(ssh.root.join(name), format!("{}\n", serde_json::to_string(&r).unwrap())).unwrap();
        let text = |t: &str| Response { ok: true, text: Some(t.into()), note: Some(note.clone()), ..Response::default() };
        answer("read", text("# Plan\n\nfirst\n"));
        answer("changed", Response { changed: true, ..text("# Plan\n\nfirst\nagent\n") });
        answer("written", Response { ok: true, note: Some(note.clone()), ..Response::default() });
        let target = crate::remote::SshTarget { opts: vec![], destination: "example-host.invalid".into() };
        let folder = Folder::remote(store::Host::ssh(target), PathBuf::from("/home/user/merging"));
        let ctx = egui::Context::default();
        let mut pane = NotePane::open(&ctx, folder, "plan.md".into());
        wait(&ctx, &mut pane, |p| p.loaded);
        type_at_end(&mut pane, 2, " mine");
        pane.due_at = Some(Instant::now());
        wait(&ctx, &mut pane, |p| !p.unsaved());
        let both = "# Plan\n\nfirst mine\nagent\n";
        assert_eq!(pane.text(), both);
        let sent = std::fs::read_to_string(&ssh.log).unwrap();
        let last = sent.lines().rfind(|l| l.contains("note_save")).expect("a save");
        let last: serde_json::Value = serde_json::from_str(last).unwrap();
        assert_eq!(last["base"], "# Plan\n\nfirst\nagent\n");
        assert_eq!(last["text"], both);
    }
}
