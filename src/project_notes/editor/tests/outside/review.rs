//! The last empty line, redo, the search field and woven highlights.

use super::{agents, marks, redo, reload, select, selected, undo, undo_all};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::typed;

#[test]
fn the_empty_last_line_the_caret_is_on_stays_under_an_appended_line() {
    let mut e = Editor::new("a\n");
    e.set_caret(1, 0);
    reload(&mut e, "a\nb");
    assert_eq!((e.text().as_str(), e.caret()), ("a\nb\n", (2, 0)));
    typed(&mut e, "mine");
    assert_eq!(e.text(), "a\nb\nmine");

    let mut e = Editor::new("a\n");
    e.set_caret(0, 1);
    reload(&mut e, "a\nb");
    assert_eq!((e.text().as_str(), e.caret()), ("a\nb", (0, 1)));
}

#[test]
fn redo_keeps_my_word_on_a_line_the_agent_changed_after_a_save() {
    let mut e = Editor::new("x");
    e.set_caret(0, 1);
    typed(&mut e, " mine");
    undo(&mut e);
    reload(&mut e, "x agent");
    redo(&mut e);
    assert!(e.text().contains("mine") && e.text().contains("agent"), "{:?}", e.text());
}

#[test]
fn a_selected_match_stays_selected_and_otherwise_the_caret_goes_with_its_words() {
    let mut e = Editor::new("one two\nthree");
    e.open_find();
    e.find_type("two");
    reload(&mut e, "above\none two\nthree");
    assert_eq!((selected(&e).as_str(), e.caret()), ("two", (1, 7)));

    let mut e = Editor::new("one two\nthree");
    e.open_find();
    e.find_type("two");
    select(&mut e, (1, 1), (1, 3));
    reload(&mut e, "above\none two\nso three");
    assert_eq!((selected(&e).as_str(), e.caret()), ("hr", (2, 6)));
    assert!(e.finding());
}

/// "one two three", of which I typed "mine " and the agent made the last word "THREE".
fn woven() -> Editor {
    let mut e = Editor::new("one two three");
    typed(&mut e, "mine ");
    let theirs = "one two THREE";
    e.take_outside("one two three", 0, theirs, &agents(theirs, &[0]));
    assert_eq!((e.text().as_str(), marks(&e)), ("mine one two THREE", vec!["mine one two THREE".to_string()]));
    e
}

#[test]
fn undo_and_redo_on_a_woven_line_keep_the_agents_highlight() {
    let mut e = woven();
    undo_all(&mut e);
    assert_eq!(e.text(), "one two THREE");
    assert_eq!(marks(&e), ["one two THREE"]);
    redo(&mut e);
    assert_eq!(e.text(), "mine one two THREE");
    assert_eq!(marks(&e), ["mine one two THREE"]);
    assert!(e.take_read().is_empty(), "nothing was edited for itself");
    typed(&mut e, "!");
    assert!(marks(&e).is_empty());
    assert_eq!(e.take_read(), [100]);
}
