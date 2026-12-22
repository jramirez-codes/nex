//! The caret and selections around what is folded: it passes over a fold and never hides in one.

use egui::{Key, Modifiers, Pos2, TouchPhase};

use crate::project_notes::editor::tests::NONE;
use crate::project_notes::editor::tests::folding::{NOTE, click_arrow, lay, open, shown};

#[test]
fn the_caret_passes_a_fold_and_never_hides_in_one() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::ArrowRight, NONE);
    assert_eq!(e.caret(), (4, 0));
    e.key(Key::ArrowLeft, NONE);
    assert_eq!(e.caret(), (0, 5));
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret().0, 4);
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 4, 5, 6, 7, 8], "moving past opens nothing");
    e.set_caret(3, 0);
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e).len(), 9, "a caret put inside opens it");
}

#[test]
fn selecting_everything_leaves_the_folds_and_copies_what_they_hide() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 4);
    e.select_all();
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);
    assert_eq!(e.copy().as_deref(), Some(NOTE));
}

#[test]
fn down_on_a_folded_last_line_stays_there() {
    for (text, line) in [("# a\nb\nc", 0), ("- x\n- a\n  - b", 1)] {
        let (mut rig, mut e) = open(text, line, 2);
        click_arrow(&mut rig, &mut e, line);
        for key in [Key::ArrowDown, Key::PageDown] {
            e.key(key, NONE);
            rig.frame(&mut e, vec![]);
            assert_eq!(e.caret(), (line, 3), "{text:?} {key:?}");
            assert_eq!(shown(&e), (0..=line).collect::<Vec<_>>(), "{text:?} {key:?}");
        }
    }
}

#[test]
fn an_undo_that_selects_folded_text_opens_the_fold() {
    let (mut rig, mut e) = open(NOTE, 1, 0);
    e.select_line();
    e.insert_text("x");
    e.set_caret(8, 0);
    rig.frame(&mut e, vec![]);
    click_arrow(&mut rig, &mut e, 0);
    assert!(lay(&e).lines[1].hidden);
    e.undo();
    rig.frame(&mut e, vec![]);
    assert_eq!(e.copy().as_deref(), Some("alpha"));
    assert!(!lay(&e).lines[1].hidden, "what a key would replace is in sight");
}

#[test]
fn clearing_a_selection_of_everything_leaves_the_last_section_folded() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 4);
    e.select_all();
    rig.frame(&mut e, vec![]);
    e.clear_selection();
    rig.frame(&mut e, vec![]);
    assert!(!e.has_selection());
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);
    assert_eq!(e.caret(), (4, 7), "the end of the folded heading");
}

#[test]
fn the_end_of_the_note_is_the_end_of_what_is_in_sight() {
    let command = Modifiers { ctrl: !cfg!(target_os = "macos"), mac_cmd: cfg!(target_os = "macos"), command: true, ..NONE };
    let folded = || {
        let (mut rig, mut e) = open("top\n# A\na\nb", 0, 0);
        click_arrow(&mut rig, &mut e, 1);
        (rig, e)
    };
    let (mut rig, mut e) = folded();
    e.key(Key::End, command);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.caret(), shown(&e)), ((1, 3), vec![0, 1]));

    let (mut rig, mut e) = folded();
    rig.touch = true;
    let below = Pos2::new(200.0, 400.0);
    rig.touch(&mut e, TouchPhase::Start, below);
    for _ in 0..40 {
        rig.frame(&mut e, vec![]);
    }
    rig.touch(&mut e, TouchPhase::End, below);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.caret(), shown(&e)), ((1, 3), vec![0, 1]));

    // Selecting to the end takes what is folded too, and leaving that selection opens nothing.
    let (mut rig, mut e) = folded();
    e.key(Key::End, Modifiers { shift: true, ..command });
    rig.frame(&mut e, vec![]);
    assert_eq!(e.copy().as_deref(), Some("top\n# A\na\nb"));
    e.key(Key::ArrowRight, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!((e.caret(), shown(&e)), ((1, 3), vec![0, 1]));
}

#[test]
fn selecting_the_line_after_selecting_all_takes_the_one_in_sight() {
    let (mut rig, mut e) = open("top\n# A\na\nb", 0, 0);
    click_arrow(&mut rig, &mut e, 1);
    e.select_all();
    rig.frame(&mut e, vec![]);
    e.select_line();
    rig.frame(&mut e, vec![]);
    assert_eq!((e.copy().as_deref(), shown(&e)), (Some("# A"), vec![0, 1]));
}

#[test]
fn a_key_after_selecting_all_starts_from_the_line_in_sight() {
    let after = [
        (Key::ArrowUp, (0, 2)),
        (Key::ArrowDown, (1, 3)),
        (Key::Home, (1, 0)),
        (Key::End, (1, 3)),
        (Key::ArrowRight, (1, 3)),
        (Key::ArrowLeft, (0, 0)),
    ];
    for (key, caret) in after {
        let (mut rig, mut e) = open("top\n# A\na\nb", 0, 0);
        click_arrow(&mut rig, &mut e, 1);
        e.select_all();
        rig.frame(&mut e, vec![]);
        e.key(key, NONE);
        rig.frame(&mut e, vec![]);
        assert_eq!((e.caret(), shown(&e)), (caret, vec![0, 1]), "{key:?}");
    }
}

#[test]
fn selecting_on_past_a_folded_end_keeps_what_is_folded() {
    let text = "top\n# A\na\nb";
    for key in [Key::ArrowDown, Key::PageDown, Key::ArrowRight, Key::End] {
        for from_all in [true, false] {
            let (mut rig, mut e) = open(text, 0, 0);
            click_arrow(&mut rig, &mut e, 1);
            if from_all {
                e.select_all();
                rig.frame(&mut e, vec![]);
            } else {
                for _ in 0..3 {
                    e.key(Key::ArrowDown, Modifiers::SHIFT);
                    rig.frame(&mut e, vec![]);
                }
            }
            e.key(key, Modifiers::SHIFT);
            rig.frame(&mut e, vec![]);
            assert_eq!(e.copy().as_deref(), Some(text), "{key:?}, all selected {from_all}");
            assert_eq!(shown(&e), [0, 1]);
        }
    }
}
