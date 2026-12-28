//! A note changed outside nex while the pane has unsaved text: both changes end up in the
//! editor and the file, and nothing is asked.

use super::*;

mod emptied;

use crate::project_notes::pane::notice::Notice;
use crate::project_notes::pane::save::{AFTER_REFUSAL, as_edited, remember_tried};

/// Put `words` at the end of line `line`.
fn type_at_end(pane: &mut NotePane, line: usize, words: &str) {
    pane.editor.set_caret(line, usize::MAX);
    pane.editor.insert_text(words);
    pane.note_changes();
}

fn agent_writes(dir: &Path, file: &str, text: &str) {
    notes::save(dir, file, text, &agent(), now_ms()).expect("the agent's edit");
}

/// Let the pane save now, and wait until nothing is unsaved.
fn settle(ctx: &egui::Context, pane: &mut NotePane) {
    pane.due_at = pane.due_at.map(|_| Instant::now());
    wait(ctx, pane, |p| !p.unsaved());
}

fn file_of(dir: &Path, pane: &NotePane) -> String {
    notes::read(dir, pane.file()).expect("the file")
}

/// A pane on a note "Plan" whose file is written as `text` before it opens.
fn open_with(name: &str, text: &str) -> (egui::Context, PathBuf, NotePane) {
    let (ctx, dir, pane) = open_plan(name);
    let file = pane.file().to_string();
    drop(pane);
    std::fs::write(notes::notes_dir(&dir).join(&file), text).expect("the file written");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), file);
    wait(&ctx, &mut pane, |p| p.loaded);
    (ctx, dir, pane)
}

#[test]
fn an_edit_of_another_line_is_merged_and_saved() {
    let (ctx, dir, mut pane) = open_plan("merge-lines");
    agent_writes(&dir, "plan.md", "# Plan\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 2, " and mine");
    settle(&ctx, &mut pane);
    let both = "# Plan\n\nfirst words and mine\nagent line\n";
    assert_eq!(pane.text(), both);
    assert_eq!(file_of(&dir, &pane), both);
    assert_eq!(md_files(&dir), ["plan.md"]);
    assert!(pane.notice().is_none(), "nothing is asked");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_tick_and_a_reword_of_one_line_are_both_kept() {
    let (ctx, dir, mut pane) = open_with("merge-tick", "# Plan\n\n- [ ] buy milk\n");
    agent_writes(&dir, "plan.md", "# Plan\n\n- [x] buy milk\n");
    pane.editor.set_caret(2, "- [ ] buy ".len());
    pane.editor.insert_text("oat ");
    pane.note_changes();
    settle(&ctx, &mut pane);
    assert_eq!(file_of(&dir, &pane), "# Plan\n\n- [x] buy oat milk\n");
    assert_eq!(pane.text(), "# Plan\n\n- [x] buy oat milk\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn text_typed_while_the_save_runs_is_in_the_result() {
    let (ctx, dir, mut pane) = open_plan("merge-during-save");
    agent_writes(&dir, "plan.md", "# Plan\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 2, " one");
    pane.due_at = Some(Instant::now());
    pane.poll(&ctx);
    type_at_end(&mut pane, 2, " two");
    wait(&ctx, &mut pane, |p| !p.save.running());
    settle(&ctx, &mut pane);
    assert_eq!(file_of(&dir, &pane), "# Plan\n\nfirst words one two\nagent line\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_re_read_merges_before_the_save() {
    let (ctx, dir, mut pane) = open_plan("merge-reread");
    type_at_end(&mut pane, 2, " mine");
    pane.due_at = Some(Instant::now() + Duration::from_secs(60));
    agent_writes(&dir, "plan.md", "# Plan\n\nfirst words\nagent line\n");
    pane.read_at = Instant::now().checked_sub(Duration::from_secs(10)).expect("a time before now");
    pane.refresh_if_stale();
    assert!(pane.reread.running());
    wait(&ctx, &mut pane, |p| !p.reread.running());
    let both = "# Plan\n\nfirst words mine\nagent line\n";
    assert_eq!(pane.text(), both);
    assert!(pane.unsaved());
    assert_eq!(pane.writes, 0, "not saved yet");
    settle(&ctx, &mut pane);
    assert_eq!(file_of(&dir, &pane), both);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_title_of_the_agents_is_followed() {
    let (ctx, dir, mut pane) = open_plan("merge-their-title");
    agent_writes(&dir, "plan.md", "# Plan B\n\nfirst words\n");
    type_at_end(&mut pane, 2, " mine");
    settle(&ctx, &mut pane);
    assert_eq!(pane.file(), "plan-b.md");
    assert_eq!(md_files(&dir), ["plan-b.md"]);
    assert_eq!(file_of(&dir, &pane), "# Plan B\n\nfirst words mine\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn my_new_title_keeps_the_agents_edit_of_the_body() {
    let (ctx, dir, mut pane) = open_plan("merge-my-title");
    agent_writes(&dir, "plan.md", "# Plan\n\nfirst words\nagent line\n");
    type_at_end(&mut pane, 0, " two");
    settle(&ctx, &mut pane);
    assert_eq!(md_files(&dir), ["plan-two.md"]);
    assert_eq!(file_of(&dir, &pane), "# Plan two\n\nfirst words\nagent line\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_changed_again_before_the_merged_text_is_saved_is_merged_again() {
    let (ctx, dir, mut pane) = open_plan("merge-twice");
    agent_writes(&dir, "plan.md", "# Plan\n\nfirst words\none\n");
    type_at_end(&mut pane, 2, " mine");
    pane.due_at = Some(Instant::now());
    pane.poll(&ctx);
    wait(&ctx, &mut pane, |p| !p.save.running());
    assert!(pane.unsaved(), "the merged text waits");
    agent_writes(&dir, "plan.md", "# Plan\n\nfirst words\none\ntwo\n");
    settle(&ctx, &mut pane);
    assert_eq!(file_of(&dir, &pane), "# Plan\n\nfirst words mine\none\ntwo\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_panes_typing_by_turns_end_up_alike() {
    let (ctx, dir, mut first) = open_plan("merge-two-panes");
    let mut second = NotePane::open(&ctx, Folder::local(dir.clone()), "plan.md".into());
    wait(&ctx, &mut second, |p| p.loaded);
    let mut panes = [&mut first, &mut second];
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let mut words = Vec::new();
    for turn in 0..60 {
        let at = random(2);
        // A line of the body, or a new one after it.
        let lines = panes[at].text().split('\n').count();
        let line = 2 + random(lines.saturating_sub(2).max(1));
        let word = format!("w{turn:02}");
        type_at_end(panes[at], line, &format!(" {word}"));
        if random(4) == 0 {
            panes[at].editor.insert_text("\n");
            panes[at].note_changes();
        }
        words.push(word);
        for pane in panes.iter_mut() {
            if random(2) == 0 {
                pane.due_at = pane.due_at.map(|_| Instant::now());
            }
            if random(3) == 0 {
                pane.read_at = Instant::now().checked_sub(Duration::from_secs(10)).expect("a time before now");
                pane.refresh_if_stale();
            }
            pane.poll(&ctx);
        }
        std::thread::sleep(Duration::from_millis(random(5) as u64));
    }
    let poll_both = |panes: &mut [&mut NotePane; 2]| {
        for pane in panes.iter_mut() {
            pane.due_at = pane.due_at.map(|_| Instant::now());
            pane.read_at = Instant::now().checked_sub(Duration::from_secs(10)).expect("a time before now");
            pane.refresh_if_stale();
            pane.poll(&ctx);
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    for _ in 0..200 {
        poll_both(&mut panes);
    }
    let writes = [panes[0].writes, panes[1].writes];
    for _ in 0..50 {
        poll_both(&mut panes);
    }
    assert_eq!([panes[0].writes, panes[1].writes], writes, "they stop writing");
    let text = file_of(&dir, panes[0]);
    assert_eq!(panes[0].text(), text);
    assert_eq!(panes[1].text(), text);
    for word in &words {
        assert!(text.contains(word.as_str()), "{word} is missing: {text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crlf_note_changed_outside_is_merged() {
    let (ctx, dir, mut pane) = open_with("merge-crlf", "# Plan\r\n\r\nfirst words\r\n");
    let path = notes::notes_dir(&dir).join(pane.file());
    std::fs::write(&path, "# Plan\r\n\r\nfirst words\r\nagent line\r\n").expect("the agent's edit");
    type_at_end(&mut pane, 2, " mine");
    settle(&ctx, &mut pane);
    let both = "# Plan\n\nfirst words mine\nagent line\n";
    assert_eq!(pane.text(), both);
    assert_eq!(as_edited(&file_of(&dir, &pane)), both);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_final_newline_stays_missing() {
    let (ctx, dir, mut pane) = open_with("merge-no-newline", "# Plan\n\nfirst words");
    agent_writes(&dir, "plan.md", "# Plan\nagent line\n\nfirst words");
    type_at_end(&mut pane, 2, " mine");
    settle(&ctx, &mut pane);
    assert_eq!(file_of(&dir, &pane), "# Plan\nagent line\n\nfirst words mine");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_empty_file_takes_both_texts() {
    let (ctx, dir, mut pane) = open_with("merge-empty", "");
    let path = notes::notes_dir(&dir).join(pane.file());
    std::fs::write(path, "agent line\n").expect("the agent's edit");
    pane.insert_text("mine");
    settle(&ctx, &mut pane);
    let text = file_of(&dir, &pane);
    assert!(text.contains("mine") && text.contains("agent line"), "{text:?}");
    assert_eq!(pane.text(), text);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_save_whose_answer_was_lost_doubles_nothing() {
    let (ctx, dir, mut pane) = open_plan("merge-lost-answer");
    type_at_end(&mut pane, 2, "\nmine");
    // The save wrote, and its answer never came.
    let sent = pane.text();
    notes::save_over(&dir, pane.file(), &pane.saved_text, &sent, &Author::You, now_ms()).expect("written");
    pane.saving_text = sent;
    assert!(pane.saved(Err(io::Error::from(io::ErrorKind::NotConnected))).is_none());
    type_at_end(&mut pane, 3, " and more");
    settle(&ctx, &mut pane);
    assert_eq!(file_of(&dir, &pane), "# Plan\n\nfirst words\nmine and more\n");
    assert_eq!(pane.text(), "# Plan\n\nfirst words\nmine and more\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn both_titles_changed_keep_both_lines_in_one_note() {
    let (ctx, dir, mut pane) = open_plan("merge-both-titles");
    agent_writes(&dir, "plan.md", "# Theirs\n\nfirst words\n");
    pane.editor.set_caret(0, 2);
    for _ in 0.."Plan".len() {
        pane.editor.key(Key::Delete, Modifiers::NONE);
    }
    pane.editor.insert_text("Mine");
    pane.note_changes();
    settle(&ctx, &mut pane);
    assert_eq!(md_files(&dir).len(), 1);
    assert_eq!(file_of(&dir, &pane), "# Mine\n# Theirs\n\nfirst words\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pane whose note was removed, and made again from its text by a save whose answer was
/// lost: `agent` then writes in the new note, and more is typed. Its end state.
fn remade_unanswered(name: &str, agent_line: &str) -> (String, String) {
    let (ctx, dir, mut pane) = open_plan(name);
    std::fs::remove_file(notes::notes_dir(&dir).join(pane.file())).expect("the file goes");
    type_at_end(&mut pane, 2, " one");
    let sent = pane.text();
    let (made, _) = store::remake(pane.folder(), &sent, &pane.remake_key).expect("made");
    pane.saving_text = sent.clone();
    assert!(pane.saved(Err(io::Error::from(io::ErrorKind::NotConnected))).is_none());
    if !agent_line.is_empty() {
        notes::save(&dir, &made.file, &format!("{sent}{agent_line}\n"), &agent(), now_ms()).expect("the agent's edit");
    }
    type_at_end(&mut pane, 2, " two");
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| !p.unsaved());
    let end = (pane.text(), file_of(&dir, &pane));
    let _ = std::fs::remove_dir_all(&dir);
    end
}

#[test]
fn typing_is_kept_when_a_remade_notes_answer_was_lost() {
    let (editor, file) = remade_unanswered("merge-remade", "");
    assert_eq!(file, "# Plan\n\nfirst words one two\n");
    assert_eq!(editor, file);
    let (editor, file) = remade_unanswered("merge-remade-agent", "agent line");
    assert_eq!(file, "# Plan\n\nfirst words one two\nagent line\n");
    assert_eq!(editor, file);
}

#[test]
fn closing_on_a_remade_note_older_than_the_text_writes_the_text() {
    let dir = temp_dir("merge-remade-close");
    let folder = Folder::local(dir.clone());
    let (sent, typed) = ("# Plan\none\n", "# Plan\none\ntwo\n");
    let (made, _) = store::remake(&folder, sent, &store::make_key()).expect("made");
    let disk = format!("{sent}agent line\n");
    notes::save(&dir, &made.file, &disk, &agent(), now_ms()).expect("the agent's edit");
    let mut close = close_of(folder, "gone.md", "# Plan\n", typed);
    close.saving_text = typed.into();
    close.tried = vec![sent.into()];
    let copy = write_copy(&temp_dir("merge-remade-close-copies"), typed).expect("a copy");
    close.copy = Some(copy.clone());
    close.write_in(Some(Ok(Done::Recreated(made.clone(), disk))), None);
    let text = notes::read(&dir, &made.file).expect("the file");
    assert!(text.contains("two") && text.contains("agent line"), "{text}");
    assert!(!copy.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_deletion_after_a_lost_answer_stays_after_a_refused_save() {
    let (ctx, dir, mut pane) = open_plan("merge-lost-then-deleted");
    type_at_end(&mut pane, 2, "\nb\nc");
    let sent = pane.text();
    notes::save_over(&dir, pane.file(), &pane.saved_text, &sent, &Author::You, now_ms()).expect("written");
    pane.saving_text = sent;
    assert!(pane.saved(Err(io::Error::from(io::ErrorKind::NotConnected))).is_none());
    pane.editor.set_caret(4, 1);
    for _ in 0..2 {
        pane.editor.key(Key::Backspace, Modifiers::NONE);
    }
    pane.note_changes();
    pane.due_at = Some(Instant::now());
    wait(&ctx, &mut pane, |p| !p.unsaved());
    assert_eq!(file_of(&dir, &pane), "# Plan\n\nfirst words\nb\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a save that found `text` in the file comes back with.
fn refusal(pane: &NotePane, text: &str) -> Done {
    Done::Changed { text: text.into(), note: pane.note.clone().expect("a note") }
}

#[test]
fn a_refused_save_is_not_taken_for_one_that_landed() {
    let (_ctx, dir, mut pane) = open_with("merge-refused-undone", "a\nX\nb");
    // `X` was deleted, that save sent, and the deletion undone while it ran.
    pane.saving_text = "a\nb".into();
    let done = refusal(&pane, "a\nX y\nb");
    pane.saved(Ok(done));
    assert!(pane.tried.is_empty());
    assert_eq!(pane.text(), "a\nX y\nb");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_that_still_holds_the_saved_text_means_no_save_landed() {
    let (_ctx, dir, mut pane) = open_plan("merge-tried-cleared");
    pane.tried = vec!["other".into()];
    let text = pane.saved_text.clone();
    pane.read_again(Reread::Text(text, None));
    assert!(pane.tried.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_first_and_the_newest_tries_are_remembered() {
    let mut tried = Vec::new();
    for text in ["1", "2", "3", "4", "5", "1", "4"] {
        remember_tried(&mut tried, text.into());
    }
    assert_eq!(tried, ["1", "3", "5", "4"]);
}

#[test]
fn saves_refused_over_and_over_are_said_and_tried_again_soon() {
    let (ctx, dir, mut pane) = open_plan("merge-keeps-changing");
    type_at_end(&mut pane, 2, " mine");
    let mut theirs = pane.saved_text.clone();
    for n in 1..=6 {
        assert_eq!(matches!(pane.notice(), Some(Notice::Changing)), n > 5, "after {} refusals", n - 1);
        theirs.push_str(&format!("line {n}\n"));
        pane.saving_text = pane.text();
        let done = refusal(&pane, &theirs);
        pane.saved(Ok(done));
        let due = pane.due_at.expect("tried again").saturating_duration_since(Instant::now());
        assert!(due <= AFTER_REFUSAL, "{due:?}");
    }
    assert!(matches!(pane.notice(), Some(Notice::Changing)));
    assert!(pane.text().contains(" mine") && pane.text().contains("line 6"), "{}", pane.text());
    notes::save(&dir, "plan.md", &theirs, &agent(), now_ms()).expect("the file as last found");
    wait(&ctx, &mut pane, |p| !p.unsaved());
    assert!(pane.notice().is_none());
    assert!(file_of(&dir, &pane).contains(" mine"));
    let _ = std::fs::remove_dir_all(&dir);
}
