//! Changing the text by key: typing, deleting, undo, cut and paste, lists.

use egui::{Key, Modifiers};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::{CTRL, NONE, SHIFT, typed};

#[test]
fn typing_and_changes() {
    let mut e = Editor::new("");
    typed(&mut e, "hello");
    assert_eq!(e.text(), "hello");
    assert!(e.take_changed());
    assert!(!e.take_changed());
    e.key(Key::ArrowLeft, NONE);
    assert!(!e.take_changed(), "a caret move is no change");
    assert_eq!(Editor::new("a\n").text(), "a\n", "a trailing newline stays");
}

#[test]
fn backspace_joins_lines_and_removes_markers() {
    let mut e = Editor::new("ab\ncd");
    e.set_caret(1, 0);
    assert!(e.key(Key::Backspace, NONE));
    assert_eq!((e.text().as_str(), e.caret()), ("abcd", (0, 2)));
    let mut e = Editor::new("- ");
    e.set_caret(0, 2);
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "", "the marker goes, not just its space");
    let mut e = Editor::new("- [ ] ");
    e.set_caret(0, 6);
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "");
    let mut e = Editor::new("ab\ncd");
    e.set_caret(0, 2);
    e.key(Key::Delete, NONE);
    assert_eq!(e.text(), "abcd");
}

#[test]
fn selecting_copying_and_cutting() {
    let mut e = Editor::new("hello");
    for _ in 0..3 {
        e.key(Key::ArrowRight, SHIFT);
    }
    assert_eq!(e.copy().as_deref(), Some("hel"));
    assert_eq!(e.cut().as_deref(), Some("hel"));
    assert_eq!(e.text(), "lo");
    assert_eq!(e.copy(), None);
    let mut e = Editor::new("one\ntwo");
    e.key(Key::A, CTRL);
    assert_eq!(e.copy().as_deref(), Some("one\ntwo"));
    typed(&mut e, "x");
    assert_eq!(e.text(), "x", "typing replaces everything");
}

#[test]
fn undo_and_redo_go_by_word() {
    let mut e = Editor::new("");
    typed(&mut e, "hello world");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "hello ");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "");
    e.key(Key::Y, CTRL);
    assert_eq!(e.text(), "hello ");
    e.key(Key::Z, Modifiers { shift: true, ..CTRL });
    assert_eq!(e.text(), "hello world");
    assert!(e.take_changed());
    e.set_text("fresh");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "fresh", "set_text starts the history over");
}

#[test]
fn pasting_lines() {
    let mut e = Editor::new("ab");
    e.set_caret(0, 1);
    e.paste("x\ny\r\nz");
    assert_eq!((e.text().as_str(), e.caret()), ("ax\ny\nzb", (2, 1)));
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "ab", "one step");
}

#[test]
fn enter_tab_and_lists() {
    let mut e = Editor::new("- a");
    e.set_caret(0, 3);
    e.key(Key::Enter, NONE);
    typed(&mut e, "b");
    assert_eq!(e.text(), "- a\n- b");
    e.key(Key::Tab, NONE);
    assert_eq!((e.text().as_str(), e.caret()), ("- a\n  - b", (1, 5)));
    e.key(Key::Tab, SHIFT);
    assert_eq!((e.text().as_str(), e.caret()), ("- a\n- b", (1, 3)));
    e.key(Key::Enter, NONE);
    e.key(Key::Enter, NONE);
    assert_eq!(e.text(), "- a\n- b\n", "Enter on an empty item ends the list");
    let mut e = Editor::new("plain");
    e.key(Key::Tab, NONE);
    assert_eq!(e.text(), "    plain");
}

#[test]
fn the_title_is_selected_for_typing() {
    let mut e = Editor::new("# Untitled\n");
    e.caret_to_title();
    e.insert_text("Plan");
    assert_eq!(e.text(), "# Plan\n");
    assert!(e.take_changed());
    let mut e = Editor::new("Untitled");
    e.caret_to_title();
    e.insert_text("Plan");
    assert_eq!(e.text(), "Plan");
}

#[test]
fn set_text_clamps_the_caret_and_is_no_change() {
    let mut e = Editor::new("long line\nsecond");
    e.set_caret(1, 5);
    e.set_text("a");
    assert_eq!((e.caret(), e.text().as_str()), ((0, 1), "a"));
    assert!(!e.take_changed());
}

#[test]
fn tab_nests_an_item_a_level_or_does_nothing() {
    let run = |text: &str, line: usize, mods: Modifiers| {
        let mut e = Editor::new(text);
        e.set_caret(line, 0);
        e.key(Key::Tab, mods);
        (e.text(), e.take_changed())
    };
    for text in ["- a\n  - b", "- a", "- a\n    - b", "x\n- a\n\ny"] {
        let last = text.lines().enumerate().filter(|(_, l)| l.contains("- ")).last().expect("an item").0;
        assert_eq!(run(text, last, NONE), (text.to_owned(), false), "as deep as it can be");
    }
    assert_eq!(run("- a\n- b", 1, NONE), ("- a\n  - b".to_owned(), true));
    // Beside an item nested by four, one press goes under it, and one comes out again.
    assert_eq!(run("- a\n    - b\n  - c", 2, NONE).0, "- a\n    - b\n      - c");
    assert_eq!(run("- a\n    - b", 1, SHIFT).0, "- a\n- b");
    assert_eq!(run("- a\n    - b\n        - c", 2, SHIFT).0, "- a\n    - b\n    - c");
    assert_eq!(run("- a", 0, SHIFT), ("- a".to_owned(), false));
}
