//! Alt+Up and Down: moving lines.

use egui::{Key, Modifiers};

use super::super::{CTRL, NONE, rules::Rng};
use super::ALT;
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold::fold_range;
use crate::project_notes::editor::model::{self, LineKind, Pos};

fn up(e: &mut Editor) {
    assert!(e.key(Key::ArrowUp, ALT));
}

fn down(e: &mut Editor) {
    assert!(e.key(Key::ArrowDown, ALT));
}

fn undo(e: &mut Editor) {
    assert!(e.key(Key::Z, CTRL));
}

/// An editor over `text` with the caret on `line`.
fn at(text: &str, line: usize) -> Editor {
    let mut e = Editor::new(text);
    e.set_caret(line, 0);
    e
}

fn select(e: &mut Editor, from: (usize, usize), to: (usize, usize)) {
    e.anchor = Some(Pos::new(from.0, from.1));
    e.caret = Pos::new(to.0, to.1);
}

/// Pressing `key` on `line` of `text` gives `after`, with the caret on `to`.
fn moves(text: &str, line: usize, key: fn(&mut Editor), after: &str, to: usize) {
    let mut e = at(text, line);
    key(&mut e);
    assert_eq!(e.text(), after, "{text:?} line {line}");
    assert_eq!(e.caret().0, to, "{text:?} line {line}");
}

#[test]
fn a_plain_line_goes_up_and_down() {
    moves("a\nb\nc", 1, up, "b\na\nc", 0);
    moves("a\nb\nc", 1, down, "a\nc\nb", 2);
}

#[test]
fn nothing_past_either_end_and_no_undo_step() {
    for (line, key) in [(0, up as fn(&mut Editor)), (1, down)] {
        let mut e = at("a\nb", 0);
        e.insert_text("x");
        e.take_changed();
        e.set_caret(line, 0);
        key(&mut e);
        assert!(!e.take_changed());
        // The last step is still the typing.
        undo(&mut e);
        assert_eq!(e.text(), "a\nb");
    }
}

#[test]
fn a_selection_moves_whole_and_stays_selected() {
    let mut e = Editor::new("a\nbb\ncc\nd");
    select(&mut e, (1, 1), (2, 1));
    up(&mut e);
    assert_eq!(e.text(), "bb\ncc\na\nd");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(0, 1)), Pos::new(1, 1)));
    down(&mut e);
    down(&mut e);
    assert_eq!(e.text(), "a\nd\nbb\ncc");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(2, 1)), Pos::new(3, 1)));
}

#[test]
fn a_selection_ending_at_column_0_leaves_that_line() {
    let mut e = Editor::new("a\nb\nc\nd");
    select(&mut e, (1, 0), (2, 0));
    up(&mut e);
    assert_eq!(e.text(), "b\na\nc\nd");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(0, 0)), Pos::new(1, 0)));
}

#[test]
fn a_selection_to_column_0_moved_to_the_bottom_stays_selected() {
    let mut e = Editor::new("a\nbb\nc");
    select(&mut e, (1, 0), (2, 0));
    down(&mut e);
    assert_eq!(e.text(), "a\nc\nbb");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(2, 0)), Pos::new(2, 2)));
    up(&mut e);
    assert_eq!(e.text(), "a\nbb\nc");
    undo(&mut e);
    undo(&mut e);
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(1, 0)), Pos::new(2, 0)));
}

#[test]
fn an_item_takes_its_children_past_a_sibling_with_children() {
    let text = "- a\n  - a1\n    - a2\n- b\n  - b1\nend";
    let swapped = "- b\n  - b1\n- a\n  - a1\n    - a2\nend";
    moves(text, 0, down, swapped, 2);
    moves(text, 3, up, swapped, 0);
}

#[test]
fn a_nested_item_passes_its_siblings_and_leaves_its_parent_a_line_at_a_time() {
    let text = "- p\n  - x\n    - x1\n  - y\n- q";
    moves(text, 3, up, "- p\n  - y\n  - x\n    - x1\n- q", 1);
    moves(text, 1, down, "- p\n  - y\n  - x\n    - x1\n- q", 2);
    moves(text, 1, up, "  - x\n    - x1\n- p\n  - y\n- q", 0);
    moves(text, 3, down, "- p\n  - x\n    - x1\n- q\n  - y", 4);
}

#[test]
fn folded_lines_move_with_what_they_hide_and_stay_folded() {
    for (text, after) in [("- a\n  - a1\n- b", "- b\n- a\n  - a1"), ("# a\none\n# b", "# b\n# a\none")] {
        let mut e = at(text, 2);
        e.toggle_fold(0);
        e.set_caret(0, 0);
        down(&mut e);
        assert_eq!(e.text(), after);
        assert_eq!(e.hidden_lines(), [false, false, true]);
        up(&mut e);
        assert_eq!(e.text(), text);
        assert_eq!(e.hidden_lines(), [false, true, false]);
    }
}

#[test]
fn a_line_goes_over_all_of_a_folded_section() {
    let mut e = at("- a\n  - a1\n  - a2\nz", 3);
    e.toggle_fold(0);
    up(&mut e);
    assert_eq!(e.text(), "z\n- a\n  - a1\n  - a2");
    down(&mut e);
    assert_eq!(e.text(), "- a\n  - a1\n  - a2\nz");
    assert_eq!(e.hidden_lines(), [false, true, true, false]);
}

#[test]
fn one_undo_restores_text_caret_and_selection_and_redo_moves_again() {
    let mut e = Editor::new("a\nbb\ncc\nd");
    select(&mut e, (2, 1), (1, 1));
    up(&mut e);
    undo(&mut e);
    assert_eq!(e.text(), "a\nbb\ncc\nd");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(2, 1)), Pos::new(1, 1)));
    assert!(e.key(Key::Y, CTRL));
    assert_eq!(e.text(), "bb\ncc\na\nd");
}

#[test]
fn three_presses_move_three_lines() {
    let mut e = at("a\nb\nc\nd", 0);
    (0..3).for_each(|_| down(&mut e));
    assert_eq!(e.text(), "b\nc\nd\na");
    assert_eq!(e.caret().0, 3);
}

#[test]
fn alt_shift_up_is_left_to_the_app() {
    assert!(!Editor::wants(Key::ArrowUp, Modifiers { shift: true, ..ALT }));
    assert!(Editor::wants(Key::ArrowUp, ALT));
}

/// A folded item that an unclosed fence made code keeps its fold for when it is code no more
/// (see `folds_come_back_when_a_code_block_above_them_is_closed`): moved out above the fence,
/// the fold is meant to return and hide a line that was in sight.
#[test]
fn an_item_moved_out_of_a_code_block_gets_its_fold_back() {
    let mut e = at("x\n- b\n  n\ny", 1);
    e.toggle_fold(1);
    e.set_caret(0, 1);
    assert!(e.key(Key::Enter, NONE));
    e.insert_text("```");
    assert_eq!(e.hidden_lines(), [false; 5]);
    select(&mut e, (2, 0), (3, 1));
    up(&mut e);
    assert_eq!(e.text(), "x\n- b\n  n\n```\ny");
    assert_eq!(e.hidden_lines(), [false, false, true, false, false]);
}

/// A random note of distinct lines.
fn note(rng: &mut Rng) -> String {
    let lines: Vec<String> = (0..2 + rng.below(12))
        .map(|i| {
            let pad = rng.pick(&["", "  ", "    ", "\t"]);
            match rng.below(10) {
                0 => format!("{} h{i}", rng.pick(&["#", "##", "###"])),
                1 | 2 => format!("{pad}- b{i}"),
                3 => format!("{pad}- [ ] t{i}"),
                4 => format!("{pad}{i}. n{i}"),
                // Blank lines told apart by their spaces.
                5 => " ".repeat(i),
                6 => format!("```f{i}"),
                _ => format!("{pad}x{i}"),
            }
        })
        .collect();
    lines.join("\n")
}

fn random_pos(rng: &mut Rng, e: &Editor) -> Pos {
    let line = rng.below(e.lines.len());
    Pos::new(line, rng.below(model::line_len(&e.lines, line) + 1))
}

/// Folds, a caret and maybe a selection, at random.
fn stir(rng: &mut Rng, e: &mut Editor) {
    match rng.below(4) {
        0 => e.toggle_fold(rng.below(e.lines.len())),
        1 => {
            e.caret = random_pos(rng, e);
            e.anchor = None;
        }
        2 => {
            e.anchor = Some(random_pos(rng, e));
            e.caret = random_pos(rng, e);
        }
        _ => {}
    }
}

/// The ids of the lines in sight.
fn in_sight(e: &mut Editor) -> Vec<u64> {
    let hidden = e.hidden_lines();
    e.ids.iter().zip(hidden).filter(|(_, h)| !h).map(|(id, _)| *id).collect()
}

/// Move once and check what must hold of it.
fn check(e: &mut Editor, key: fn(&mut Editor), context: &str) {
    // Settles the folds as the move will.
    let seen = in_sight(e);
    let (lines, ids, caret, anchor) = (e.lines.clone(), e.ids.clone(), e.caret, e.anchor);
    let kinds = model::classify(&lines);
    let hidden = e.folds.hidden(&lines, &kinds);
    let mut block = e.selected_lines();
    while hidden[block.start] {
        block.start -= 1;
    }
    let edits = e.edits;
    key(e);
    if e.edits == edits {
        assert_eq!((&e.lines, &e.ids), (&lines, &ids), "{context}");
        return;
    }
    let now = |i: usize| e.ids.iter().position(|id| *id == ids[i]).unwrap_or_else(|| panic!("lost a line: {context}"));
    assert_eq!(e.lines.len(), lines.len(), "{context}");
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(&e.lines[now(i)], line, "{context}");
    }
    // The block: the selected lines, what their items have under them and what they hide.
    for i in block.clone() {
        if kinds[i].is_list() {
            block.end = block.end.max(fold_range(&lines, &kinds, i).map_or(0, |r| r.end));
        }
    }
    while block.clone().any(|i| kinds[i].is_list() && fold_range(&lines, &kinds, i).is_some_and(|r| r.end > block.end)) {
        block.end += 1;
    }
    while block.end < lines.len() && hidden[block.end] {
        block.end += 1;
    }
    let first = now(block.start);
    for (k, i) in block.clone().enumerate() {
        assert_eq!(now(i), first + k, "the block came apart: {context}");
    }
    let outside: Vec<usize> = (0..lines.len()).filter(|i| !block.contains(i)).map(now).collect();
    assert!(outside.is_sorted(), "other lines changed places: {context}");
    let after = in_sight(e);
    // Only a fold on a line that was code may come back and hide what was in sight.
    let new_kinds = model::classify(&e.lines);
    let back: Vec<u64> = (0..e.lines.len())
        .filter(|&f| e.folds.is_folded(f) && ids.iter().position(|id| *id == e.ids[f]).is_some_and(|was| kinds[was] == LineKind::Code))
        .flat_map(|f| fold_range(&e.lines, &new_kinds, f).into_iter().flatten())
        .map(|i| e.ids[i])
        .collect();
    assert!(seen.iter().all(|id| after.contains(id) || back.contains(id)), "a line went out of sight: {context}");
    if anchor.is_none() {
        assert_eq!(e.ids[e.caret.line], ids[caret.line], "{context}");
        assert!(after.contains(&e.ids[e.caret.line]), "{context}");
    }
    let moved = (e.lines.clone(), e.caret, e.anchor);
    undo(e);
    assert_eq!((&e.lines, &e.ids, e.caret, e.anchor), (&lines, &ids, caret, anchor), "{context}");
    assert!(e.key(Key::Y, CTRL));
    assert_eq!((&e.lines, e.caret, e.anchor), (&moved.0, moved.1, moved.2), "{context}");
}

#[test]
fn random_moves_keep_every_line() {
    for seed in 0..600_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let text = note(&mut rng);
        let mut e = Editor::new(&text);
        for step in 0..20 {
            stir(&mut rng, &mut e);
            let key = rng.pick(&[up as fn(&mut Editor), down]);
            let context = format!("seed {seed} step {step}: {:?} {:?} {:?}", e.lines, e.anchor, e.caret);
            check(&mut e, key, &context);
            if rng.below(6) == 0 {
                e.key(Key::Z, CTRL);
            }
        }
    }
}
