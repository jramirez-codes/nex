//! [`Editor::take_outside`]: someone else changes the note while it is open.

mod random;

use std::collections::HashSet;
use std::time::Instant;

use egui::{Key, Pos2, TouchPhase};
use nex_host::notes::{FreshLine, line_hash};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::{CTRL, Rig, typed};

/// The file, `base` until now, becomes `theirs`; the text was last saved at `saved_at`.
fn take(e: &mut Editor, base: &str, saved_at: u64, theirs: &str) {
    e.take_outside(base, saved_at, theirs, &[]);
}

/// The same with nothing of the user's unsaved.
fn reload(e: &mut Editor, theirs: &str) {
    let (base, saved_at) = (e.text(), e.edit_count());
    take(e, &base, saved_at, theirs);
}

fn undo(e: &mut Editor) {
    e.key(Key::Z, CTRL);
}

fn redo(e: &mut Editor) {
    e.key(Key::Y, CTRL);
}

/// Undo until it does nothing more.
fn undo_all(e: &mut Editor) {
    while !e.undo.is_empty() {
        undo(e);
    }
}

/// The selected text's ends.
fn select(e: &mut Editor, from: (usize, usize), to: (usize, usize)) {
    e.set_caret(from.0, from.1);
    e.move_to(Pos::new(to.0, to.1), true);
}

fn selected(e: &Editor) -> String {
    let (a, b) = e.selection().expect("something selected");
    assert_eq!(a.line, b.line);
    e.lines[a.line].chars().skip(a.col).take(b.col - a.col).collect()
}

#[test]
fn lines_added_around_leave_the_caret_and_selection_on_their_words() {
    let mut e = Editor::new("one two\nthree");
    select(&mut e, (0, 4), (0, 7));
    reload(&mut e, "new above\none two\nbelow\nthree");
    assert_eq!((selected(&e).as_str(), e.caret()), ("two", (1, 7)));
    assert!(!e.take_changed());
}

#[test]
fn a_reworded_caret_line_keeps_the_caret_on_its_word() {
    let mut e = Editor::new("alpha beta gamma");
    e.set_caret(0, 8);
    reload(&mut e, "a much longer start beta gamma");
    assert_eq!(e.caret(), (0, 22), "still after `be`");
    reload(&mut e, "a much longer start beta and then some");
    assert_eq!(e.caret(), (0, 22));
}

#[test]
fn a_deleted_caret_line_puts_the_caret_where_it_was() {
    let mut e = Editor::new("one\ntwo\nthree");
    e.set_caret(1, 2);
    reload(&mut e, "one\nthree");
    assert_eq!(e.caret(), (1, 0));
    reload(&mut e, "");
    assert_eq!((e.text().as_str(), e.caret()), ("", (0, 0)));
}

#[test]
fn unsaved_typing_and_the_other_change_are_both_in_the_text() {
    let mut e = Editor::new("top\nbottom");
    e.set_caret(1, 6);
    typed(&mut e, " mine");
    e.take_changed();
    let count = e.edit_count();
    take(&mut e, "top\nbottom", 0, "theirs\ntop\nbottom");
    assert_eq!((e.text().as_str(), e.caret()), ("theirs\ntop\nbottom mine", (2, 11)));
    assert!(!e.take_changed());
    assert!(e.edit_count() > count);
}

#[test]
fn a_change_the_text_already_has_changes_nothing() {
    let mut e = Editor::new("one");
    typed(&mut e, "x");
    let (count, caret) = (e.edit_count(), e.caret());
    take(&mut e, "one", 0, "xone");
    assert_eq!((e.text().as_str(), e.edit_count(), e.caret()), ("xone", count, caret));
}

#[test]
fn the_scroll_stays() {
    let mut rig = Rig::new();
    let text: String = (0..200).map(|n| format!("line {n}\n")).collect();
    let mut e = Editor::new(&text);
    rig.frame(&mut e, vec![]);
    e.scroll.set(300.0);
    rig.frame(&mut e, vec![]);
    let at = e.scroll.pos;
    reload(&mut e, &format!("added\n{text}"));
    rig.frame(&mut e, vec![]);
    assert_eq!(e.scroll.pos, at);
}

#[test]
fn the_search_field_keeps_its_match_selected() {
    let mut e = Editor::new("one two\nthree");
    e.open_find();
    e.find_type("two");
    reload(&mut e, "above\none two\nthree");
    assert_eq!((selected(&e).as_str(), e.caret()), ("two", (1, 7)));
    assert!(e.finding());
}

/// Where col `col` of line `line` is on screen.
fn spot(e: &Editor, line: usize, col: usize) -> Pos2 {
    let lay = e.layout().expect("a layout");
    let r = lay.caret_rect(line, col);
    Pos2::new(lay.left + r.min.x + 1.0, r.center().y - e.scroll.pos)
}

#[test]
fn a_held_fingers_word_selection_goes_on_from_the_same_word() {
    let mut rig = Rig::new();
    let mut e = Editor::new("one two three\nlast");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let finger = spot(&e, 0, 5);
    rig.touch(&mut e, TouchPhase::Start, finger);
    for _ in 0..20 {
        rig.time += 0.05;
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.selection(), Some((Pos::new(0, 4), Pos::new(0, 7))));
    reload(&mut e, "added\nmore\none two three\nlast");
    rig.frame(&mut e, vec![]);
    let to = spot(&e, 2, 10);
    rig.touch(&mut e, TouchPhase::Move, to);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.selection(), Some((Pos::new(2, 4), Pos::new(2, 13))), "from `two` to `three`");
}

#[test]
fn undo_takes_back_my_word_and_leaves_the_agents_line() {
    let mut e = Editor::new("start");
    e.set_caret(0, 5);
    typed(&mut e, " word");
    take(&mut e, "start", 0, "start\nagent");
    assert_eq!(e.text(), "start word\nagent");
    undo(&mut e);
    undo_all(&mut e);
    assert_eq!(e.text(), "start\nagent");
    redo(&mut e);
    redo(&mut e);
    assert_eq!(e.text(), "start word\nagent");
}

#[test]
fn several_changes_between_my_steps_all_stay() {
    let mut e = Editor::new("first\nlast");
    e.set_caret(0, 5);
    typed(&mut e, " m1");
    reload(&mut e, "first m1\nt1\nlast");
    e.set_caret(2, 4);
    typed(&mut e, " m2");
    reload(&mut e, "t2\nfirst m1\nt1\nlast m2");
    reload(&mut e, "t2\nfirst m1\nt1\nt3\nlast m2");
    let all = e.text();
    let mut steps = 0;
    while !e.undo.is_empty() {
        undo(&mut e);
        steps += 1;
        for word in ["t1", "t2", "t3"] {
            assert!(e.text().contains(word), "{word} gone: {:?}", e.text());
        }
    }
    // Both words were saved and the agent kept them, so they are the file's and stay or go
    // only as the user's own steps.
    assert_eq!(e.text(), "t2\nfirst\nt1\nt3\nlast");
    for _ in 0..steps {
        redo(&mut e);
    }
    assert_eq!(e.text(), all);
}

#[test]
fn words_reworded_by_the_agent_after_a_save_are_not_undone() {
    let mut e = Editor::new("abc ");
    e.set_caret(0, 4);
    typed(&mut e, "def");
    reload(&mut e, "abc xyz");
    undo(&mut e);
    assert_eq!(e.text(), "abc xyz");
    undo_all(&mut e);
    assert_eq!(e.text(), "abc xyz");
}

#[test]
fn undoing_a_split_after_a_save_keeps_the_words_of_both() {
    let mut e = Editor::new("last line t7");
    e.set_caret(0, 9);
    e.enter();
    let saved = e.text();
    reload(&mut e, &saved.replacen("last line", "last line t57", 1));
    undo(&mut e);
    assert!(e.text().contains("t7") && e.text().contains("t57"), "{:?}", e.text());
}

#[test]
fn an_unsaved_clash_keeps_both_and_undo_leaves_theirs() {
    let mut e = Editor::new("x");
    select(&mut e, (0, 0), (0, 1));
    typed(&mut e, "y");
    take(&mut e, "x", 0, "z");
    assert_eq!(e.text(), "y\nz");
    undo_all(&mut e);
    assert_eq!(e.text(), "z");
    redo(&mut e);
    assert_eq!(e.text(), "y\nz");
}

#[test]
fn undo_keeps_a_folded_section_folded() {
    let mut e = Editor::new("# A\nunder\n# B\nend");
    e.toggle_fold(0);
    e.set_caret(3, 3);
    typed(&mut e, "mine");
    reload(&mut e, "new\n# A\nunder\n# B\nendmine");
    undo(&mut e);
    assert_eq!(e.text(), "new\n# A\nunder\n# B\nend");
    assert_eq!(e.folded_away(), [false, false, true, false, false]);
}

#[test]
fn a_ticked_box_is_undone_under_an_agents_change() {
    let mut rig = Rig::new();
    let mut e = Editor::new("- [ ] task\nrest");
    rig.frame(&mut e, vec![]);
    e.checkpoint();
    e.lines[0] = "- [x] task".to_string();
    e.edited();
    take(&mut e, "- [ ] task\nrest", 0, "- [ ] task\nrest\nagent");
    assert_eq!(e.text(), "- [x] task\nrest\nagent");
    undo(&mut e);
    assert_eq!(e.text(), "- [ ] task\nrest\nagent");
}

/// The agent's lines `at` of `theirs`.
fn agents(theirs: &str, at: &[usize]) -> Vec<FreshLine> {
    let lines: Vec<&str> = theirs.split('\n').collect();
    at.iter().map(|&line| FreshLine { line, hash: line_hash(lines[line]), id: 100 + line as u64 }).collect()
}

fn marks(e: &Editor) -> Vec<String> {
    let mut marks = e.fresh_marks();
    marks.sort();
    marks
}

#[test]
fn the_agents_lines_are_marked_where_they_are_and_stay_marked_through_undo() {
    let mut e = Editor::new("top");
    e.set_caret(0, 3);
    e.enter();
    typed(&mut e, "mine");
    let theirs = "a1\ntop\na2";
    e.take_outside("top", 0, theirs, &agents(theirs, &[0, 2]));
    assert_eq!(e.text(), "a1\ntop\nmine\na2");
    assert_eq!(marks(&e), ["a1", "a2"]);
    undo_all(&mut e);
    assert_eq!(e.text(), "a1\ntop\na2");
    assert_eq!(marks(&e), ["a1", "a2"]);
    while !e.redo.is_empty() {
        redo(&mut e);
    }
    assert_eq!(e.text(), "a1\ntop\nmine\na2");
    assert_eq!(marks(&e), ["a1", "a2"]);
    assert!(e.take_read().is_empty());
}

#[test]
fn a_woven_line_stays_marked_until_i_edit_it_or_the_note_is_loaded_anew() {
    let woven = || {
        let mut e = Editor::new("one two three");
        e.set_caret(0, 0);
        typed(&mut e, "mine ");
        let theirs = "one two THREE";
        e.take_outside("one two three", 0, theirs, &agents(theirs, &[0]));
        assert_eq!(e.text(), "mine one two THREE");
        e.set_fresh(&[]);
        assert_eq!(marks(&e), ["mine one two THREE"]);
        e
    };
    let mut e = woven();
    typed(&mut e, "!");
    assert!(marks(&e).is_empty());
    assert_eq!(e.take_read(), [100]);
    let mut e = woven();
    e.set_text("mine one two THREE");
    assert!(marks(&e).is_empty());
}

#[test]
fn changes_with_no_typing_between_are_kept_as_one() {
    let mut e = Editor::new("start");
    for n in 0..300 {
        reload(&mut e, &format!("start {n}"));
        assert_eq!(e.outsides.len(), 0);
    }
    e.set_caret(0, 0);
    typed(&mut e, "m ");
    for n in 0..300 {
        let base = if n == 0 { "start 299".to_string() } else { format!("start 299\nt{}", n - 1) };
        take(&mut e, &base, 0, &format!("start 299\nt{n}"));
        assert_eq!(e.outsides.len(), 1);
    }
    assert_eq!(e.text(), "m start 299\nt299");
    undo_all(&mut e);
    assert_eq!(e.text(), "start 299\nt299");
}

#[test]
fn empty_texts_and_a_missing_final_newline() {
    let mut e = Editor::new("");
    reload(&mut e, "a\n");
    assert_eq!(e.text(), "a\n");
    reload(&mut e, "a");
    assert_eq!(e.text(), "a");
    reload(&mut e, "");
    assert_eq!(e.text(), "");
    typed(&mut e, "mine");
    take(&mut e, "", 0, "theirs\n");
    let ids: HashSet<u64> = e.ids.iter().copied().collect();
    assert_eq!(ids.len(), e.lines.len());
    assert!(e.text().contains("mine") && e.text().contains("theirs"));
}

#[test]
fn a_long_note_with_a_full_history_takes_a_change_quickly() {
    let text: String = (0..20_000).map(|n| format!("line number {n}\n")).collect();
    let mut e = Editor::new(&text);
    for n in 0..200 {
        e.set_caret(n, 0);
        typed(&mut e, "m ");
    }
    let base = e.text();
    let theirs = format!("agent\n{base}");
    let saved_at = e.edit_count();
    let start = Instant::now();
    take(&mut e, &base, saved_at, &theirs);
    let took = start.elapsed();
    println!("take_outside on 20,000 lines: {took:?}");
    assert!(took.as_secs_f64() < 2.0, "{took:?}");
    undo(&mut e);
    assert!(e.lines[0] == "agent");
}
