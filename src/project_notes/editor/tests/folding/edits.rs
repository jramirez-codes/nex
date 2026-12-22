//! Folds while the text changes: they stay with their lines, and open for what is put in.

use egui::{Key, Modifiers};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::folding::{NOTE, click_arrow, lay, open, shown};
use crate::project_notes::editor::tests::{NONE, Rig};

#[test]
fn a_fold_stays_with_its_line_through_edits_and_undo() {
    let (mut rig, mut e) = open(NOTE, 4, 0);
    click_arrow(&mut rig, &mut e, 5);
    e.insert_text("new\n");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4, 5, 6, 9]);
    let command =
        if cfg!(target_os = "macos") { Modifiers { command: true, mac_cmd: true, ..NONE } } else { Modifiers { ctrl: true, command: true, ..NONE } };
    e.key(Key::Z, command);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), NOTE);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4, 5, 8]);
}

#[test]
fn enter_on_a_folded_heading_opens_it() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.caret(), (1, 0));
    assert_eq!(shown(&e).len(), 10);
}

#[test]
fn delete_at_the_end_of_a_folded_line_opens_it() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::Delete, NONE);
    rig.frame(&mut e, vec![]);
    assert!(e.text().starts_with("# Onealpha\n"));
    assert_eq!(shown(&e).len(), 8);
}

#[test]
fn deleting_a_folded_section_folds_nothing_else() {
    let (mut rig, mut e) = open("# a\nb\n# c\nd", 2, 0);
    click_arrow(&mut rig, &mut e, 0);
    (e.anchor, e.caret) = (Some(Pos::new(0, 0)), Pos::new(2, 0));
    e.key(Key::Delete, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "# c\nd");
    assert_eq!(shown(&e), [0, 1]);
}

#[test]
fn keys_after_an_edit_in_the_same_frame_know_the_folds() {
    let (mut rig, mut e) = open("x\n# A\nb", 0, 1);
    click_arrow(&mut rig, &mut e, 1);
    e.key(Key::Enter, NONE);
    e.key(Key::Delete, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "x\n# A\nb");
    assert_eq!(shown(&e), [0, 1], "the fold is still closed");

    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.insert_text("s");
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret().0, 4, "past what is folded");
    e.insert_text("s");
    e.key(Key::ArrowUp, NONE);
    assert_eq!(e.caret().0, 0);
    e.insert_text("s");
    e.key(Key::ArrowRight, NONE);
    assert_eq!(e.caret(), (4, 0));
    rig.frame(&mut e, vec![]);
    assert!(lay(&e).lines[1].hidden);
}

#[test]
fn tab_with_everything_selected_opens_the_fold_it_edits_in() {
    for (text, mods, after) in [("# A\n- w\n- x", NONE, "# A\n- w\n  - x"), ("# A\n- y\n  - x", Modifiers::SHIFT, "# A\n- y\n- x")] {
        let (mut rig, mut e) = open(text, 0, 3);
        click_arrow(&mut rig, &mut e, 0);
        e.select_all();
        rig.frame(&mut e, vec![]);
        assert_eq!(shown(&e), [0]);
        e.key(Key::Tab, mods);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.text(), after);
        assert_eq!(shown(&e).len(), text.lines().count(), "the edited line is in sight");
    }
}

#[test]
fn folds_come_back_when_a_code_block_above_them_is_closed() {
    let (mut rig, mut e) = open("# A\n\n# B\nb\n# C\n- c\n  - d", 1, 0);
    click_arrow(&mut rig, &mut e, 2);
    click_arrow(&mut rig, &mut e, 5);
    assert_eq!(shown(&e), [0, 1, 2, 4, 5]);
    e.insert_text("```");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e).len(), 7, "code folds nothing");
    assert!((0..7).all(|l| lay(&e).fold_arrow(l).is_none() || l == 0));
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    e.insert_text("```");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 5, 6], "folded again, a line lower");
}

#[test]
fn a_line_put_in_at_the_end_of_a_folded_section_is_in_sight() {
    let start = |rig: &mut Rig| {
        let mut e = Editor::new("# A\na\n# B\nb");
        rig.frame(&mut e, vec![]);
        click_arrow(rig, &mut e, 0);
        e.set_caret(2, 0);
        rig.frame(&mut e, vec![]);
        assert_eq!(shown(&e), [0, 2, 3]);
        e
    };
    let mut rig = Rig::new();
    let mut e = start(&mut rig);
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);
    let mut e = start(&mut rig);
    e.paste("new\n");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "# A\na\nnew\n# B\nb");
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);
}

#[test]
fn ending_a_list_after_a_folded_item_leaves_it_folded() {
    let (mut rig, mut e) = open("- a\n  - b\n- ", 2, 2);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "- a\n  - b\n");
    assert_eq!(shown(&e), [0, 2]);
}

#[test]
fn typed_lines_and_an_indented_one_stay_in_sight() {
    let (mut rig, mut e) = open("# A\na\n# B\nb", 2, 0);
    click_arrow(&mut rig, &mut e, 0);
    e.insert_text("new\n");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "# A\na\nnew\n# B\nb");
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);

    let (mut rig, mut e) = open("- a\n  - b\n- c", 2, 3);
    click_arrow(&mut rig, &mut e, 0);
    (e.anchor, e.caret) = (Some(Pos::new(0, 2)), Pos::new(2, 3));
    e.key(Key::Tab, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "- a\n  - b\n  - c");
    assert_eq!(shown(&e), [0, 1, 2]);
}

#[test]
fn a_typed_heading_marker_shows_on_a_phone() {
    let (mut rig, mut e) = (Rig::new(), Editor::new("\npara"));
    (rig.width, rig.touch) = (360.0, true);
    rig.frame(&mut e, vec![]);
    for typed in ["#", "##", "###", "### "] {
        e.insert_text(&typed[typed.len() - 1..]);
        rig.frame(&mut e, vec![]);
        let texts = rig.frame(&mut e, vec![]);
        assert!(texts.iter().any(|t| t == typed), "{typed:?} in {texts:?}");
    }
    e.set_caret(1, 0);
    rig.frame(&mut e, vec![]);
    let texts = rig.frame(&mut e, vec![]);
    assert!(texts.iter().any(|t| t == "### "), "with the caret elsewhere too: {texts:?}");
}

#[test]
fn an_edit_hides_nothing_that_was_in_sight() {
    let run = |text: &str, fold: usize, from: Option<(usize, usize)>, to: (usize, usize), key: Key, mods: Modifiers, after: &str| {
        let (mut rig, mut e) = open(text, text.lines().count() - 1, 0);
        click_arrow(&mut rig, &mut e, fold);
        assert!(shown(&e).len() < text.lines().count());
        e.set_caret(to.0, to.1);
        e.anchor = from.map(|(l, c)| Pos::new(l, c));
        rig.frame(&mut e, vec![]);
        assert_eq!(lay(&e).lines[fold].fold, Some(true), "still folded");
        e.key(key, mods);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.text(), after);
        assert_eq!(shown(&e).len(), after.lines().count(), "all of {after:?} is in sight");
    };
    run("- x\n  - p\n    - q\n  - r", 1, None, (1, 5), Key::Tab, Modifiers::SHIFT, "- x\n- p\n    - q\n  - r");
    run("## A\na\n## B\nb", 0, None, (0, 2), Key::Backspace, NONE, "# A\na\n## B\nb");
    run("# A\na\n# B\nb", 0, Some((0, 3)), (2, 3), Key::Delete, NONE, "# A\nb");
    run("# Notes\na\n# Notes\nb", 0, Some((0, 0)), (2, 0), Key::Delete, NONE, "# Notes\nb");
    // The same lines all through: only where the edit was tells which are left.
    run("# N\na\n# N\na", 0, Some((0, 0)), (2, 0), Key::Delete, NONE, "# N\na");
}

#[test]
fn a_fence_that_comes_and_goes_brings_back_only_the_fold_it_stopped() {
    let (mut rig, mut e) = open("- a\n  - b\n    - c\n      - d\nend", 4, 0);
    click_arrow(&mut rig, &mut e, 2);
    click_arrow(&mut rig, &mut e, 0);
    assert_eq!(shown(&e), [0, 4]);
    e.set_text("- a\n  - b\n```\n    - c\n      - d\nend");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 2, 3, 4, 5]);
    e.set_text("- a\n  - b\n    - c\n      - d\nend");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 4], "c was in sight and stays, d is folded under it again");
}
