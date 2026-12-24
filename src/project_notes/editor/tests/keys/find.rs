//! Find in the note: what matches, stepping through it, folds, and the highlights.

use egui::{Key, Modifiers, Rect};

use super::super::{CTRL, NONE, Rig, SHIFT, rules::Rng};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;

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
        assert!(e.key(Key::F, CTRL));
        for _ in 0..25 {
            let before = e.text();
            let mut replaced = false;
            let moved = match rng.below(8) {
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
                    false
                }
                _ => {
                    e.key(Key::Escape, NONE);
                    e.key(Key::F, CTRL);
                    false
                }
            };
            assert!(replaced || e.text() == before, "seed {seed}");
            check(&mut e, moved, seed);
        }
    }
}
