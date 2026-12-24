//! Alt+Up and Down: moving lines.

mod random;

use egui::{Key, Modifiers};

use super::super::{CTRL, NONE};
use super::ALT;
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, Pos};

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

/// An editor over `text` with `fold` folded and the caret on `line`.
fn folded(text: &str, fold: usize, line: usize) -> Editor {
    let mut e = Editor::new(text);
    e.toggle_fold(fold);
    e.set_caret(line, 0);
    e
}

/// Pressing `key` changes nothing and records no undo step.
fn stays(mut e: Editor, key: fn(&mut Editor)) {
    let (text, steps) = (e.text(), e.undo.len());
    e.take_changed();
    key(&mut e);
    assert_eq!((e.text(), e.undo.len()), (text.clone(), steps), "{text:?}");
    assert!(!e.take_changed(), "{text:?}");
}

#[test]
fn a_folded_heading_keeps_its_section() {
    let (text, swapped) = ("# a\nx\n# b\ny", "# b\ny\n# a\nx");
    let mut e = folded(text, 0, 0);
    down(&mut e);
    assert_eq!(e.text(), swapped);
    assert_eq!(e.hidden_lines(), [false, false, false, true]);
    down(&mut e);
    assert_eq!(e.text(), swapped);
    up(&mut e);
    assert_eq!(e.text(), text);
    assert_eq!(e.hidden_lines(), [false, true, false, false]);
}

#[test]
fn a_folded_section_moved_to_the_bottom_stays_folded_over_the_final_newline() {
    let mut e = folded("# a\nx\n# b\ny\n", 0, 0);
    e.toggle_fold(2);
    down(&mut e);
    assert_eq!(e.text(), "# b\ny\n# a\nx\n");
    assert_eq!(e.hidden_lines(), [false, true, false, true, true]);
    // The other one, moved there by what goes over it.
    up(&mut e);
    assert_eq!(e.text(), "# a\nx\n# b\ny\n");
    assert_eq!(e.hidden_lines(), [false, true, false, true, true]);
}

#[test]
fn a_folded_heading_goes_over_a_whole_section_with_its_sub_headings() {
    let (text, after) = ("# a\nx\n# b\n## c\ny\n# d", "# b\n## c\ny\n# a\nx\n# d");
    let mut e = folded(text, 0, 0);
    down(&mut e);
    assert_eq!(e.text(), after);
    assert_eq!(e.hidden_lines(), [false, false, false, false, true, false]);
    up(&mut e);
    assert_eq!(e.text(), text);
}

#[test]
fn a_folded_heading_does_not_go_above_the_first_heading() {
    stays(folded("p\n# a\nx", 1, 1), up);
    stays(folded("## a\nx\n# b\ny", 0, 0), up);
}

#[test]
fn an_item_goes_past_a_whole_fenced_block() {
    let (text, after) = ("- a\n  - a1\n```\ncode\n```\nz", "```\ncode\n```\n- a\n  - a1\nz");
    moves(text, 0, down, after, 3);
    moves(after, 3, up, text, 0);
    // An item-by-item step that lands on one.
    moves("- a\n```\nc\n```\n- b", 4, up, "- a\n- b\n```\nc\n```", 1);
    // Code left of the items around it doesn't end them.
    moves("- a\n  ```\nc\n  ```\n- b", 4, up, "- b\n- a\n  ```\nc\n  ```", 0);
}

#[test]
fn a_line_goes_past_a_whole_table() {
    let (text, after) = ("z\n| x |\n|---|\n| y |\nw", "| x |\n|---|\n| y |\nz\nw");
    moves(text, 0, down, after, 3);
    moves(after, 3, up, text, 0);
    // Rows left of the items around them don't end them.
    moves("- a\n  | x |\n|---|\n- b", 3, up, "- b\n- a\n  | x |\n|---|", 0);
}

#[test]
fn a_row_moves_a_line_at_a_time() {
    let (text, after) = ("| h |\n|---|\n| a |\n| b |", "| h |\n|---|\n| b |\n| a |");
    moves(text, 2, down, after, 3);
    moves(after, 3, up, text, 2);
    // Out of the table's end.
    moves("| h |\n|---|\n| a |\nz", 2, down, "| h |\n|---|\nz\n| a |", 3);
}

#[test]
fn nothing_goes_down_past_an_unclosed_fence() {
    for text in ["- a\n  - a1\n```\nx", "p\n```\nx", "- a\n```", "- a\n- b\n  ```\n  x"] {
        for end in ["", "\n"] {
            stays(at(&format!("{text}{end}"), 0), down);
        }
    }
    // From inside it, a line at a time.
    moves("```\na\nb", 2, up, "```\nb\na", 1);
}

#[test]
fn undo_folds_again_what_a_move_opened() {
    let mut e = folded("z\n# a\nx", 1, 0);
    down(&mut e);
    assert_eq!((e.text().as_str(), e.hidden_lines()), ("# a\nx\nz", vec![false; 3]));
    undo(&mut e);
    assert_eq!((e.text().as_str(), e.hidden_lines()), ("z\n# a\nx", vec![false, false, true]));
    assert!(e.key(Key::Y, CTRL));
    assert_eq!((e.text().as_str(), e.hidden_lines()), ("# a\nx\nz", vec![false; 3]));
    undo(&mut e);
    assert_eq!(e.hidden_lines(), [false, false, true]);
}

#[test]
fn a_folded_item_that_takes_in_a_line_opens_until_undone() {
    let text = "p\n- a\n  x\n- b\n    c";
    let mut e = folded(text, 1, 0);
    select(&mut e, (0, 0), (1, 1));
    down(&mut e);
    assert_eq!(e.text(), "- b\np\n- a\n  x\n    c");
    assert_eq!(e.hidden_lines(), [false; 5]);
    undo(&mut e);
    assert_eq!(e.text(), text);
    assert_eq!(e.hidden_lines(), [false, false, true, false, false]);
}

#[test]
fn an_item_holding_an_open_fence_stays_in_the_note() {
    stays(at("- a\n  ```\n  x\n", 0), down);
    stays(at("p\n- a\n  ```\n  x\n", 1), up);
}

#[test]
fn nothing_goes_up_above_a_line_that_would_become_code() {
    stays(at("- p\n- a\n  ```\n  x", 1), up);
}

#[test]
fn a_blank_line_moved_last_keeps_being_a_line() {
    for line in [(2, up as fn(&mut Editor)), (1, down)] {
        let mut e = at("a\n\nb", line.0);
        (line.1)(&mut e);
        assert_eq!(e.text(), "a\nb\n\n");
        undo(&mut e);
        assert_eq!(e.text(), "a\n\nb");
    }
    let mut e = at("a\n\nb", 2);
    up(&mut e);
    down(&mut e);
    assert_eq!(e.text(), "a\n\nb\n");
}

#[test]
fn a_folded_heading_goes_past_the_hidden_headings_of_a_section() {
    let text = "## a\nx\n# b\ny\n## c\nz";
    let mut e = folded(text, 0, 0);
    e.toggle_fold(2);
    down(&mut e);
    assert_eq!(e.text(), "# b\ny\n## c\nz\n## a\nx");
    // At the end it is under `# b`, which opens to keep it in sight.
    assert_eq!(e.hidden_lines(), [false, false, false, false, false, true]);
    undo(&mut e);
    assert_eq!(e.text(), text);
    assert_eq!(e.hidden_lines(), [false, true, false, true, true, true]);
}

#[test]
fn folded_headings_of_one_level_both_stay_folded() {
    let (text, after) = ("# a\nx\n# b\ny\n## c\nz", "# b\ny\n## c\nz\n# a\nx");
    let mut e = folded(text, 0, 0);
    e.toggle_fold(2);
    down(&mut e);
    assert_eq!(e.text(), after);
    assert_eq!(e.hidden_lines(), [false, true, true, true, false, true]);
    up(&mut e);
    assert_eq!(e.text(), text);
    assert_eq!(e.hidden_lines(), [false, true, false, true, true, true]);
}

#[test]
fn a_folded_item_that_a_line_left_takes_in_the_next_until_undone() {
    let text = "p\n- b\n  a\n# d\n    x";
    let mut e = folded(text, 1, 3);
    up(&mut e);
    assert_eq!(e.text(), "p\n# d\n- b\n  a\n    x");
    // `# d` ended what was under `- b`: without it, `x` is under it too.
    assert_eq!(e.hidden_lines(), [false; 5]);
    undo(&mut e);
    assert_eq!(e.text(), text);
    assert_eq!(e.hidden_lines(), [false, false, true, false, false]);
}

#[test]
fn a_folded_heading_whose_end_left_takes_in_what_follows_until_undone() {
    let text = "### h\n    x\n# g\n\t- [ ] t\ny";
    let mut e = folded(text, 0, 2);
    select(&mut e, (2, 0), (3, 1));
    up(&mut e);
    assert_eq!(e.text(), "# g\n\t- [ ] t\n### h\n    x\ny");
    // `# g` ended the section of `### h`: without it, `y` is in it too.
    assert_eq!(e.hidden_lines(), [false; 5]);
    undo(&mut e);
    assert_eq!(e.text(), text);
    assert_eq!(e.hidden_lines(), [false, true, false, false, false]);
}

#[test]
fn a_selection_left_wholly_under_a_fold_opens_it() {
    let mut e = folded("y\n# k\nz\n# g\n", 1, 0);
    select(&mut e, (2, 1), (3, 0));
    down(&mut e);
    assert_eq!(e.text(), "y\n# g\n# k\nz\n");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(3, 1)), Pos::new(4, 0)));
    assert_eq!(e.hidden_lines(), [false; 5]);
}

#[test]
fn the_empty_line_after_a_final_newline_stays_last() {
    for (line, key) in [(1, down as fn(&mut Editor)), (2, up), (2, down)] {
        stays(at("a\nb\n", line), key);
    }
    moves("a\nb\n", 1, up, "b\na\n", 0);
    // Only the very last one.
    moves("a\nb\n\n\n", 1, down, "a\n\nb\n\n", 2);
    let mut e = Editor::new("a\nb\nc\n");
    select(&mut e, (1, 0), (3, 0));
    up(&mut e);
    assert_eq!(e.text(), "b\nc\na\n");
    assert_eq!((e.anchor, e.caret), (Some(Pos::new(0, 0)), Pos::new(2, 0)));
    stays(folded("# a\nx\n", 0, 0), down);
}

#[test]
fn a_selection_from_a_fence_leaves_what_is_code() {
    let select_all_of = |text: &str, from: usize, to: usize| {
        let mut e = Editor::new(text);
        let end = model::line_len(&e.lines, to);
        select(&mut e, (from, 0), (to, end));
        e
    };
    stays(select_all_of("```\nx\n```\n~~~\ny", 0, 2), down);
    stays(select_all_of("p\n```\nx", 1, 2), up);
    // From inside a block, over its end.
    stays(select_all_of("```\nx\n```\np", 1, 2), down);
    // A whole block does move, past text and past another one.
    let mut e = select_all_of("```\nx\n```\np\n~~~\ny\n~~~", 0, 2);
    down(&mut e);
    assert_eq!(e.text(), "p\n```\nx\n```\n~~~\ny\n~~~");
    down(&mut e);
    assert_eq!(e.text(), "p\n~~~\ny\n~~~\n```\nx\n```");
    // A fence alone moves to resize its block.
    moves("```\nx\n```\np", 2, down, "```\nx\np\n```", 3);
}
