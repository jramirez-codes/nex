//! Find in the note: what matches, stepping through it, folds, and the highlights.

use egui::{Key, Modifiers, Rect};

use super::super::{CTRL, NONE, Rig, SHIFT, rules::Rng};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold::fold_range;
use crate::project_notes::editor::model::{self, Pos};
use crate::ui::search_bar::SEARCH_ROOM;

/// The field open on `e` with `query` typed into it.
fn found(e: &mut Editor, query: &str) {
    assert!(e.key(Key::F, CTRL));
    e.insert_text(query);
}

/// The matches' lines and columns.
fn matches(e: &Editor) -> Vec<(usize, usize, usize)> {
    e.find.as_ref().unwrap().matches.iter().map(|(a, b)| (a.line, a.col, b.col)).collect()
}

fn index(e: &Editor) -> Option<usize> {
    e.find_field().unwrap().index
}

/// The selection as a line and its columns.
fn selected(e: &Editor) -> Option<(usize, usize, usize)> {
    e.selection().map(|(a, b)| (a.line, a.col, b.col))
}

#[test]
fn every_match_is_found_by_chars_with_smart_case() {
    let mut e = Editor::new("abab ab\näb Äb AB\naaa\na\nb");
    found(&mut e, "ab");
    assert_eq!(matches(&e), [(0, 0, 2), (0, 2, 4), (0, 5, 7), (1, 6, 8)]);
    e.key(Key::Escape, NONE);
    found(&mut e, "äb");
    assert_eq!(matches(&e), [(1, 0, 2), (1, 3, 5)], "umlauts, either case");
    e.key(Key::Escape, NONE);
    found(&mut e, "Äb");
    assert_eq!(matches(&e), [(1, 3, 5)], "a capital asks for the case");
    e.key(Key::Escape, NONE);
    found(&mut e, "aa");
    assert_eq!(matches(&e), [(2, 0, 2)], "not overlapping");
    e.key(Key::Escape, NONE);
    found(&mut e, "a\nb");
    assert_eq!(e.find_field().unwrap().query, "a", "only the first line is typed");
    e.key(Key::Backspace, NONE);
    e.insert_text("ab");
    assert!(!matches(&e).contains(&(3, 0, 2)), "none across lines");
}

#[test]
fn typing_goes_to_the_first_match_from_the_caret_and_keys_step() {
    let mut e = Editor::new("ab\nxx ab\nab");
    e.set_caret(1, 0);
    found(&mut e, "a");
    assert_eq!(selected(&e), Some((1, 3, 4)));
    e.insert_text("b");
    assert_eq!((selected(&e), index(&e)), (Some((1, 3, 5)), Some(1)));
    let steps = [(Key::Enter, NONE, 2), (Key::Enter, NONE, 0), (Key::Enter, SHIFT, 2), (Key::F3, NONE, 0)];
    let steps = steps.into_iter().chain([(Key::F3, SHIFT, 2), (Key::ArrowUp, NONE, 1), (Key::ArrowDown, NONE, 2)]);
    for (key, modifiers, at) in steps {
        assert!(e.key(key, modifiers));
        assert_eq!(index(&e), Some(at), "{key:?} {modifiers:?}");
        assert_eq!(selected(&e), Some(matches(&e)[at]));
    }
    // A click elsewhere: the next one from there, either way.
    e.set_caret(1, 1);
    e.key(Key::Enter, NONE);
    assert_eq!(index(&e), Some(1));
    e.set_caret(1, 1);
    e.key(Key::Enter, SHIFT);
    assert_eq!(index(&e), Some(0));
    // Backspace searches from the last step, and an emptied query leaves the selection.
    e.key(Key::Backspace, NONE);
    assert_eq!(selected(&e), Some((0, 0, 1)));
    e.key(Key::Backspace, NONE);
    assert_eq!((index(&e), matches(&e).len(), selected(&e)), (None, 0, Some((0, 0, 1))));
    e.insert_text("zz");
    assert_eq!((index(&e), selected(&e)), (None, Some((0, 0, 1))), "no match keeps the selection");
    assert!(e.key(Key::Enter, NONE));
    assert_eq!(selected(&e), Some((0, 0, 1)));
}

#[test]
fn esc_and_ctrl_f_close_and_leave_the_match_selected() {
    for (key, modifiers) in [(Key::Escape, NONE), (Key::F, CTRL)] {
        let mut e = Editor::new("one two");
        found(&mut e, "two");
        assert!(e.key(key, modifiers));
        assert!(!e.finding());
        assert_eq!(selected(&e), Some((0, 4, 7)));
        e.insert_text("2");
        assert_eq!(e.text(), "one 2");
    }
}

#[test]
fn nothing_changes_the_text_while_the_field_is_open() {
    let mut e = Editor::new("- one\n- two");
    found(&mut e, "two");
    e.insert_text("x");
    e.paste("y\nz");
    for (key, modifiers) in [(Key::Backspace, NONE), (Key::Enter, NONE), (Key::B, CTRL), (Key::Tab, NONE), (Key::Delete, NONE)] {
        assert!(e.key(key, modifiers), "{key:?}");
    }
    assert_eq!(e.cut(), None, "nor is the match cut out");
    let focus_move = Modifiers { ctrl: true, command: true, alt: true, ..NONE };
    assert!(!e.key(Key::ArrowDown, focus_move), "the app's shortcuts still reach it");
    assert_eq!(e.text(), "- one\n- two");
    assert!(!e.take_changed());
}

#[test]
fn a_match_in_a_folded_section_opens_it_and_no_other() {
    let mut e = Editor::new("# a\n## b\n- c\n  - needle\n# d\nneedle");
    for line in [2, 1, 0, 4] {
        e.toggle_fold(line);
    }
    assert!(e.hidden_lines()[3] && e.hidden_lines()[5]);
    found(&mut e, "needle");
    let hidden = e.hidden_lines();
    assert!(!hidden[3], "every fold around the match opens");
    assert!(hidden[5], "one not reached stays folded");
    e.key(Key::Enter, NONE);
    assert!(!e.hidden_lines()[5]);
}

#[test]
fn a_text_replaced_under_the_field_is_searched_again() {
    let mut e = Editor::new("ab ab ab\nab");
    found(&mut e, "ab");
    for _ in 0..3 {
        e.key(Key::Enter, NONE);
    }
    e.set_text("xx ab");
    e.refresh_find();
    assert_eq!((matches(&e), index(&e)), (vec![(0, 3, 5)], Some(0)));
    e.set_text("");
    e.refresh_find();
    assert_eq!((matches(&e).len(), index(&e)), (0, None));
    e.set_text("ab");
    assert!(e.key(Key::Enter, NONE), "a step searches again by itself");
    assert_eq!(selected(&e), Some((0, 0, 2)));
}

/// Whether lines `of` are hidden.
fn hidden(e: &mut Editor, of: [usize; 3]) -> [bool; 3] {
    let hidden = e.hidden_lines();
    of.map(|l| hidden[l])
}

#[test]
fn only_the_current_match_keeps_its_folds_open() {
    let mut e = Editor::new("# a\nno\n# b\n## in\nneedle one\n# c\nneedle two\n# d\nx");
    for line in [0, 3, 2, 5, 7] {
        e.toggle_fold(line);
    }
    let lines = [1, 4, 6];
    assert_eq!(hidden(&mut e, lines), [true; 3]);
    assert!(e.key(Key::F, CTRL));
    e.insert_text("n");
    assert_eq!(hidden(&mut e, lines), [false, true, true]);
    for c in ["e", "e", "d", "l", "e"] {
        e.insert_text(c);
        assert_eq!(hidden(&mut e, lines), [true, false, true], "{c}");
    }
    e.key(Key::Enter, NONE);
    assert_eq!(hidden(&mut e, lines), [true, true, false]);
    e.key(Key::Enter, NONE);
    assert_eq!(hidden(&mut e, lines), [true, false, true]);
    e.insert_text("zz");
    assert_eq!(hidden(&mut e, lines), [true, false, true], "no match changes nothing");
    e.key(Key::Backspace, NONE);
    e.key(Key::Backspace, NONE);
    e.key(Key::Escape, NONE);
    assert_eq!(hidden(&mut e, lines), [true, false, true], "closing leaves the match in sight");
    assert!(e.hidden_lines()[8], "one never reached");
}

#[test]
fn folds_the_user_opened_or_closed_are_left_alone() {
    let mut e = Editor::new("# a\nneedle\n# b\nneedle\n# c\nx");
    e.toggle_fold(0);
    e.toggle_fold(2);
    found(&mut e, "needle");
    // Closed and opened again by hand: theirs now.
    e.toggle_fold(0);
    e.refresh_find();
    e.toggle_fold(0);
    e.refresh_find();
    e.set_caret(2, 0);
    e.key(Key::Enter, NONE);
    assert_eq!(hidden(&mut e, [1, 3, 5]), [false, false, false]);
}

#[test]
fn typing_searches_from_where_the_caret_was_put() {
    let mut e = Editor::new("ab\nab\nab");
    found(&mut e, "a");
    e.set_caret(1, 1);
    e.insert_text("b");
    assert_eq!(selected(&e), Some((2, 0, 2)));
    e.set_caret(1, 0);
    e.key(Key::Backspace, NONE);
    assert_eq!(selected(&e), Some((1, 0, 1)));
}

#[test]
fn opening_and_closing_leaves_a_scrolled_note_where_it_was() {
    let mut rig = Rig::new();
    let mut e = Editor::new(&"line\n".repeat(200));
    rig.frame(&mut e, Vec::new());
    assert!(e.key(Key::F, CTRL));
    assert_eq!(e.scroll.pos, 0.0, "the top stays the top");
    e.key(Key::Escape, NONE);
    e.scroll.set(500.0);
    rig.frame(&mut e, Vec::new());
    assert!(e.key(Key::F, CTRL));
    assert_eq!(e.scroll.pos, 500.0 + SEARCH_ROOM);
    rig.frame(&mut e, Vec::new());
    e.key(Key::Escape, NONE);
    rig.frame(&mut e, Vec::new());
    assert_eq!(e.scroll.pos, 500.0);
}

/// How many rects a frame of `e` paints.
fn rects(rig: &mut Rig, e: &mut Editor) -> Vec<Rect> {
    rig.frame(e, Vec::new());
    rig.frame(e, Vec::new());
    rig.rects.clone()
}

#[test]
fn a_frame_paints_each_visible_match() {
    let mut rig = Rig::new();
    // No caret to count.
    rig.focused = false;
    let mut e = Editor::new("one ab\n\nab and ab");
    let plain = rects(&mut rig, &mut e).len();
    found(&mut e, "ab");
    assert_eq!(rects(&mut rig, &mut e).len(), plain + 3);
    let dark = rig.theme.card.to_opaque();
    assert!(rig.tinted.iter().any(|(c, _)| *c == dark), "the current match's text is dark");

    let mut long = Editor::new(&"ab\n\n".repeat(200));
    let plain = rects(&mut rig, &mut long).len();
    found(&mut long, "ab");
    let painted = rects(&mut rig, &mut long).len() - plain;
    assert!(painted > 0 && painted < 100, "only those on screen: {painted}");
}

const LINES: [&str; 12] = ["# ab", "## Ba a", "### ab", "- a b", "  - aA", "    - b ab", "```", "ab ba", "", "äÄ a", "aaaa", "b"];
const QUERIES: [&str; 6] = ["a", "b", "A", " ", "ä", "Ä"];

fn note(rng: &mut Rng) -> String {
    let count = 1 + rng.below(12);
    (0..count).map(|_| rng.pick(&LINES)).collect::<Vec<_>>().join("\n")
}

/// Every match of `query`, the obvious way.
fn brute(text: &str, query: &str) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    let query: Vec<char> = query.chars().collect();
    let fold = |c: &[char]| -> String {
        let s: String = c.iter().collect();
        if query.iter().any(|c| c.is_uppercase()) { s } else { s.to_lowercase() }
    };
    for (line, text) in text.split('\n').enumerate() {
        let chars: Vec<char> = text.chars().collect();
        let mut free = 0;
        for col in 0..chars.len() {
            let end = col + query.len();
            if !query.is_empty() && col >= free && end <= chars.len() && fold(&chars[col..end]) == fold(&query) {
                out.push((line, col, end));
                free = end;
            }
        }
    }
    out
}

/// Every fold in `folded` that isn't around the current match is still folded.
fn check_folds(e: &mut Editor, folded: &[u64], seed: u64) {
    let Some(at) = index(e) else { return };
    let line = matches(e)[at].0;
    let now = e.folded_ids();
    let kinds = model::classify(&e.lines);
    for id in folded.iter().filter(|id| !now.contains(id)) {
        let fold = e.ids.iter().position(|i| i == id).and_then(|l| fold_range(&e.lines, &kinds, l));
        assert!(fold.is_some_and(|f| f.contains(&line)), "seed {seed}: line {line} isn't in fold {id}");
    }
}

fn check(e: &mut Editor, moved: bool, seed: u64) {
    let query = e.find_field().unwrap().query.to_string();
    let found = matches(e);
    assert_eq!(found, brute(&e.text(), &query), "seed {seed}: {query:?}");
    assert_eq!(index(e).is_some(), !found.is_empty(), "seed {seed}");
    assert!(index(e).is_none_or(|i| i < found.len()), "seed {seed}");
    let Some(at) = index(e) else { return };
    if moved {
        assert_eq!(selected(e), Some(found[at]), "seed {seed}");
        assert!(!e.hidden_lines()[found[at].0], "seed {seed}");
    }
    if selected(e) != Some(found[at]) {
        return;
    }
    let mut seen = vec![false; found.len()];
    for _ in 0..found.len() {
        e.key(Key::Enter, NONE);
        let i = index(e).unwrap();
        assert!(!std::mem::replace(&mut seen[i], true), "seed {seed}: {i} twice");
    }
    assert_eq!(index(e), Some(at), "seed {seed}: round again");
}

#[test]
fn random_searches_stay_true() {
    for seed in 0..200_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut e = Editor::new(&note(&mut rng));
        for _ in 0..4 {
            let line = rng.below(e.lines.len());
            e.toggle_fold(line);
        }
        let line = rng.below(e.lines.len());
        e.caret = Pos::new(line, 0);
        e.anchor = None;
        let mut folded = e.folded_ids();
        assert!(e.key(Key::F, CTRL));
        for _ in 0..25 {
            let before = e.text();
            let mut replaced = false;
            let moved = match rng.below(9) {
                0..=2 => {
                    e.insert_text(rng.pick(&QUERIES));
                    true
                }
                3 => {
                    let had = !e.find_field().unwrap().query.is_empty();
                    e.key(Key::Backspace, NONE);
                    had
                }
                4 => {
                    e.key(Key::Enter, NONE);
                    true
                }
                5 => {
                    e.key(Key::Enter, SHIFT);
                    true
                }
                6 => {
                    e.set_text(&note(&mut rng));
                    e.refresh_find();
                    replaced = true;
                    folded = e.folded_ids();
                    false
                }
                7 => {
                    let line = rng.below(e.lines.len());
                    let id = e.ids[line];
                    e.toggle_fold(line);
                    e.refresh_find();
                    folded.retain(|&f| f != id);
                    false
                }
                _ => {
                    e.key(Key::Escape, NONE);
                    folded = e.folded_ids();
                    e.key(Key::F, CTRL);
                    false
                }
            };
            assert!(replaced || e.text() == before, "seed {seed}");
            check_folds(&mut e, &folded, seed);
            check(&mut e, moved, seed);
            check_folds(&mut e, &folded, seed);
        }
    }
}

/// The field open on `text` with `query` found, then the text replaced by `new`.
fn reload(text: &str, query: &str, new: &str) -> Editor {
    let mut e = Editor::new(text);
    found(&mut e, query);
    e.set_text(new);
    e
}

/// Close the field and type `x`; the text.
fn typed_over(e: &mut Editor) -> String {
    assert!(e.key(Key::Escape, NONE));
    e.insert_text("x");
    e.text()
}

#[test]
fn a_reload_keeps_the_match_selected_where_it_went() {
    // No frame between the reload and Esc.
    let mut e = reload("one\nneedle\n", "needle", "new line\none\nneedle\n");
    assert_eq!((selected(&e), index(&e)), (Some((2, 0, 6)), Some(0)));
    assert_eq!(typed_over(&mut e), "new line\none\nx\n");
    // The same line's second match, not the one now at the old place.
    let mut e = Editor::new("ab ab");
    found(&mut e, "ab");
    e.key(Key::Enter, NONE);
    e.set_text("ab\nab ab");
    assert_eq!((selected(&e), index(&e)), (Some((1, 3, 5)), Some(2)));
    // And typing goes on from it.
    e.insert_text("z");
    e.key(Key::Backspace, NONE);
    assert_eq!(selected(&e), Some((1, 3, 5)));
}

#[test]
fn a_reload_that_drops_the_match_selects_the_next_or_nothing() {
    let mut e = reload("ab\nxx ab\ncd\nab", "xx", "ab\ncd\nab xx");
    assert_eq!((selected(&e), index(&e)), (Some((2, 3, 5)), Some(0)), "moved within the text");
    let mut e2 = Editor::new("ab one\nkeep ab two\nab three");
    e2.set_caret(1, 0);
    found(&mut e2, "ab");
    e2.set_text("ab one\nab three");
    assert_eq!(selected(&e2), Some((1, 0, 2)), "the line is gone: the next match");
    e2.set_text("ab\nzz");
    assert_eq!(selected(&e2), Some((0, 0, 2)), "none after it: the first");
    e.set_text("nothing here");
    assert_eq!((selected(&e), index(&e), e.anchor), (None, None, None));
    assert_eq!(typed_over(&mut e).replacen('x', "", 1), "nothing here", "nothing replaced");
}

#[test]
fn a_reload_after_the_caret_was_put_elsewhere_selects_nothing() {
    let mut e = Editor::new("needle\nother words");
    found(&mut e, "needle");
    e.anchor = Some(Pos::new(1, 0));
    e.caret = Pos::new(1, 5);
    e.set_text("top\nneedle\nother words");
    assert_eq!((e.selection(), e.caret), (None, Pos::new(2, 5)), "the caret goes with its line");
    assert_eq!(index(&e), Some(0));
}

#[test]
fn a_reload_with_the_field_closed_is_as_before() {
    let mut e = Editor::new("one\nneedle");
    found(&mut e, "needle");
    e.key(Key::Escape, NONE);
    e.set_text("new line\none\nneedle");
    assert_eq!(selected(&e), Some((1, 0, 3)), "the columns stay, clamped to the line");
}

#[test]
fn a_reload_scrolls_nothing_and_opens_no_fold() {
    let mut rig = Rig::new();
    let text = format!("needle\n# a\nneedle\n# b\nx{}", "\nline".repeat(200));
    let mut e = Editor::new(&text);
    e.toggle_fold(1);
    found(&mut e, "needle");
    rig.frame(&mut e, Vec::new());
    e.scroll.set(400.0);
    rig.frame(&mut e, Vec::new());
    // The match's line goes: the next one is folded away.
    e.set_text(&text.replacen("needle\n", "", 1));
    rig.frame(&mut e, Vec::new());
    rig.frame(&mut e, Vec::new());
    assert!(e.hidden_lines()[1], "still folded");
    assert_eq!((selected(&e), index(&e)), (None, None));
    assert_eq!(e.scroll.pos, 400.0);
}

#[test]
fn a_reload_whose_only_other_match_is_folded_selects_nothing_until_a_step() {
    let folded = || {
        let mut rig = Rig::new();
        let mut e = Editor::new("needle\n# a\nneedle");
        e.toggle_fold(1);
        found(&mut e, "needle");
        e.set_text("# a\nneedle");
        rig.frame(&mut e, Vec::new());
        assert_eq!((selected(&e), index(&e), e.find_field().unwrap().count), (None, None, 1));
        assert!(e.hidden_lines()[1], "still folded");
        e
    };
    let mut e = folded();
    assert_eq!(typed_over(&mut e).matches("needle").count(), 1, "nothing replaced");
    for modifiers in [NONE, SHIFT] {
        let mut e = folded();
        assert!(e.key(Key::Enter, modifiers));
        assert_eq!((selected(&e), index(&e)), (Some((1, 0, 6)), Some(0)));
        assert!(!e.hidden_lines()[1]);
    }
}

#[test]
fn a_reload_keeps_to_the_matchs_own_line() {
    let mut e = reload("aa needle\nneedle", "needle", "needle\nneedle");
    assert_eq!((selected(&e), index(&e)), (Some((0, 0, 6)), Some(0)));
    assert_eq!(typed_over(&mut e), "x\nneedle");
    // The nearest one on it.
    let e = reload("aaaa needle b", "needle", "needle a needle b");
    assert_eq!(selected(&e), Some((0, 9, 15)));
}

#[test]
fn a_reload_opens_no_fold_where_the_match_was() {
    let mut rig = Rig::new();
    let mut e = Editor::new("# a\nh\n# b\nneedle");
    e.toggle_fold(0);
    found(&mut e, "needle");
    rig.frame(&mut e, Vec::new());
    e.set_text("# a\nh\ni\nj\n# b\nneedle");
    rig.frame(&mut e, Vec::new());
    assert_eq!(e.hidden_lines(), [false, true, true, true, false, false]);
    assert_eq!(selected(&e), Some((5, 0, 6)));
    // Nor when the match goes, and its place is folded away.
    e.set_text("# a\nh\ni\nj\nk\nl\nm");
    rig.frame(&mut e, Vec::new());
    assert_eq!((selected(&e), e.caret), (None, Pos::new(0, 3)));
    assert_eq!(e.hidden_lines(), [false, true, true, true, true, true, true]);
}
