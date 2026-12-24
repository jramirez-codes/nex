//! What the second review found.

use std::time::{Duration, Instant};

use egui::Key;

use super::super::super::CTRL;
use super::{at, marked, pasted, press, twice};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::formatting::Mark;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::model::inline::{shown_col, spans};

const URL: &str = "http://new.example";

#[test]
fn a_links_text_reads_its_formatting() {
    let read = |text: &str| spans(text).into_iter().map(|s| (s.text, s.bold, s.link)).collect::<Vec<_>>();
    let run = |text: &str, bold, link| (text.to_string(), bold, link);
    assert_eq!(read("[see **this**](u) x"), [run("see ", false, true), run("this", true, true), run(" x", false, false)]);
    // The markers inside are hidden too.
    assert_eq!(shown_col(&spans("[see **this**](u) x"), 17), 8);
    assert_eq!(read("[[1]](u)"), [run("[1]", false, true)]);
    assert_eq!(read("[[a](u)](v)"), [run("[", false, false), run("a", false, true), run("](v)", false, false)]);
    assert!(spans("[`a]`](u)").iter().any(|s| s.code && s.link));
    assert!(spans("[a [b](u)").iter().all(|s| !s.link || s.text == "b"));
}

#[test]
fn links_in_links_are_read_quickly() {
    // Each level once took twice the time of the one inside it.
    let started = Instant::now();
    let text = format!("{}a{}", "[".repeat(200), "](u)".repeat(200));
    let read = spans(&text);
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert_eq!(read.iter().filter(|s| s.link).map(|s| s.text.as_str()).collect::<Vec<_>>(), ["a"]);
}

#[test]
fn formatted_text_is_linked() {
    for (before, after) in [
        ("see ^`foo`| x", "see [`foo`](#)| x"),
        ("^see **this**| now", "[see **this**](#)| now"),
        ("see ^[1]| x", "see [[1]](#)| x"),
        // Selected with its marker, an item stays one.
        ("^- item|", "- [item](#)|"),
        ("^- [ ] a **b**|", "- [ ] [a **b**](#)|"),
        ("**a ^b** c|", "[**a b** c](#)|"),
    ] {
        assert_eq!(pasted(before, URL), after.replace('#', URL), "{before:?}");
    }
    press(Key::K, "see ^`foo`| x", "see [`foo`](|) x");
    press(Key::K, "_wo|rd_", "[_word_](|)");
    press(Key::K, "**a ^b** c|", "[**a b** c](|)");
}

#[test]
fn a_url_never_replaces_text_that_cant_be_linked() {
    for before in ["a ^[b|", "`x ^y| z`", "[a ^b| c](u)"] {
        let mut e = at(before);
        e.paste(URL);
        assert_eq!(marked(&e), marked(&at(before)), "{before:?}");
        assert!(e.undo.is_empty(), "{before:?}");
    }
}

#[test]
fn only_the_selected_part_comes_off_around_other_formatting() {
    press(Key::B, "**p `^code|` r**", "**p** `^code|` **r**");
    press(Key::B, "**a *^b|* c**", "**a** *^b|* **c**");
    press(Key::B, "one __tw^o wor|ds__", "one **tw**^o wor|**ds**");
}

#[test]
fn markers_in_a_selection_dont_count() {
    let mut e = at("^**bold**|");
    e.key(Key::I, CTRL);
    assert_eq!(e.text(), "***bold***");
    e.key(Key::I, CTRL);
    assert_eq!(e.text(), "**bold**");
    for (key, off) in [(Key::B, "*both*"), (Key::I, "**both**")] {
        let mut e = at("^***both***|");
        e.key(key, CTRL);
        assert_eq!(e.text(), off);
        e.key(key, CTRL);
        assert_eq!(e.text(), "***both***");
    }
}

#[test]
fn an_empty_pair_goes_wherever_it_reads() {
    twice(Key::I, "**some | text**", "**some *|* text**", "**some | text**");
    press(Key::K, "*a | b*", "*a [|]() b*");
    for (first, second) in [(Key::B, Key::I), (Key::I, Key::B)] {
        let mut e = at("|");
        e.key(first, CTRL);
        let one = marked(&e);
        e.key(second, CTRL);
        assert_eq!(marked(&e), "***|***", "{first:?} then {second:?}");
        e.key(second, CTRL);
        assert_eq!(marked(&e), one);
        e.key(first, CTRL);
        assert_eq!(marked(&e), "|");
    }
    for key in [Key::B, Key::I, Key::K] {
        press(key, "`a | b`", "`a | b`");
    }
    // Across a link's end. (Ctrl+K there selects its address.)
    for key in [Key::B, Key::I] {
        press(key, "[a](u | v)", "[a](u | v)");
    }
}

#[test]
fn no_press_changes_what_a_line_is() {
    for key in [Key::B, Key::I, Key::K] {
        press(key, "- [ ]|", "- [ ]|");
        press(key, "#|", "#|");
    }
}

#[test]
fn with_nothing_selected_a_neighbour_is_left_alone() {
    twice(Key::B, "**a** b|", "**a** **b|**", "**a** b|");
    // Joined where it would not read otherwise.
    press(Key::B, "**a**b|", "**ab|**");
}

#[test]
fn a_long_line_takes_a_mark_quickly() {
    let line = "**bold** and some plain text ".repeat(3500);
    let mut e = Editor::new(&line);
    (e.anchor, e.caret) = (Some(Pos::new(0, 0)), Pos::new(0, line.len()));
    let started = Instant::now();
    e.toggle_mark(Mark::Italic);
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert_eq!(e.text().len(), line.len() + 2);
}
