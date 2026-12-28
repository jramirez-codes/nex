//! A merged change keeps the view on its text.

use egui::{Event, Modifiers, PointerButton, Pos2, TouchPhase};

use super::{reload, select, selected, spot};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;

fn note() -> String {
    (0..100).map(|n| format!("line {n}\n")).collect()
}

/// `note()` shown, scrolled down by `scroll`.
fn shown(rig: &mut Rig, scroll: f32) -> Editor {
    let mut e = Editor::new(&note());
    rig.frame(&mut e, vec![]);
    e.scroll.set(scroll);
    rig.frame(&mut e, vec![]);
    e
}

/// Where the line reading `text` is on screen.
fn height(e: &Editor, text: &str) -> f32 {
    let line = e.lines.iter().position(|l| l == text).expect("the line");
    spot(e, line, 0).y
}

/// Where the top of the line reading `text` is on screen (a zoom changes its height).
fn top(e: &Editor, text: &str) -> f32 {
    let line = e.lines.iter().position(|l| l == text).expect("the line");
    e.layout().expect("a layout").caret_rect(line, 0).min.y - e.scroll.pos
}

fn added(text: &str) -> String {
    format!("a\nb\nc\nd\ne\n{text}")
}

#[test]
fn the_text_stays_where_it_is() {
    // The caret is off screen: the top of the view is held.
    let mut rig = Rig::new();
    let mut e = shown(&mut rig, 300.0);
    let top = e.layout().and_then(|l| l.at(0.0, e.scroll.pos)).expect("a line at the top");
    let text = e.lines[top.line].clone();
    let before = height(&e, &text);
    reload(&mut e, &added(&note()));
    rig.frame(&mut e, vec![]);
    assert!((height(&e, &text) - before).abs() < 0.5);
}

#[test]
fn the_caret_on_screen_stays_where_it_is() {
    let mut rig = Rig::new();
    let mut e = shown(&mut rig, 0.0);
    e.set_caret(3, 2);
    rig.frame(&mut e, vec![]);
    let before = height(&e, "line 3");
    reload(&mut e, &added(&note()));
    rig.frame(&mut e, vec![]);
    assert!((height(&e, "line 3") - before).abs() < 0.5);
}

#[test]
fn at_the_very_top_without_the_caret_the_view_stays_at_the_top() {
    let mut rig = Rig::new();
    rig.focused = false;
    let mut e = shown(&mut rig, 0.0);
    reload(&mut e, &added(&note()));
    rig.frame(&mut e, vec![]);
    assert_eq!(e.scroll.pos, 0.0);
}

#[test]
fn a_deleted_top_line_leaves_the_next_one_where_it_is() {
    let mut rig = Rig::new();
    let mut e = shown(&mut rig, 300.0);
    let top = e.layout().and_then(|l| l.at(0.0, e.scroll.pos)).expect("a line at the top").line;
    let next = e.lines[top + 1].clone();
    let before = height(&e, &next);
    let without: Vec<&str> = e.lines.iter().enumerate().filter(|(n, _)| *n != top).map(|(_, l)| l.as_str()).collect();
    let without = added(&without.join("\n"));
    reload(&mut e, &without);
    rig.frame(&mut e, vec![]);
    assert!((height(&e, &next) - before).abs() < 0.5);
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

#[test]
fn a_held_mouse_drag_selects_the_same_text_after_lines_are_added_above() {
    let mut rig = Rig::new();
    let mut e = shown(&mut rig, 0.0);
    let (from, to) = (spot(&e, 2, 0), spot(&e, 4, 6));
    rig.frame(&mut e, vec![Event::PointerMoved(from), button(from, true)]);
    rig.frame(&mut e, vec![Event::PointerMoved(to)]);
    rig.frame(&mut e, vec![]);
    let held = e.selection().map(|(a, b)| (a.line, a.col, b.line, b.col));
    assert_eq!(held, Some((2, 0, 4, 6)));
    reload(&mut e, &added(&note()));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let held = e.selection().map(|(a, b)| (a.line, a.col, b.line, b.col));
    assert_eq!(held, Some((7, 0, 9, 6)));
}

#[test]
fn a_held_finger_keeps_its_selection_after_lines_are_added_above() {
    let mut rig = Rig::new();
    let mut e = shown(&mut rig, 0.0);
    let finger = spot(&e, 3, 2);
    rig.touch(&mut e, TouchPhase::Start, finger);
    for _ in 0..20 {
        rig.time += 0.05;
        rig.frame(&mut e, vec![]);
    }
    // On to the next line, and held there.
    let to = spot(&e, 4, 2);
    rig.touch(&mut e, TouchPhase::Move, to);
    rig.frame(&mut e, vec![]);
    let held = e.selection().map(|(a, b)| (a.line, a.col, b.line, b.col));
    assert_eq!(held, Some((3, 0, 4, 4)));
    reload(&mut e, &added(&note()));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let held = e.selection().map(|(a, b)| (a.line, a.col, b.line, b.col));
    assert_eq!(held, Some((8, 0, 9, 4)));
}

#[test]
fn the_selection_keeps_its_words() {
    let mut e = Editor::new("one two\nthree");
    select(&mut e, (0, 4), (0, 7));
    reload(&mut e, "above\none two\nthree");
    assert_eq!(selected(&e), "two");
}

#[test]
fn a_zoom_in_the_same_frame_still_holds_the_text() {
    let mut rig = Rig::new();
    let mut e = shown(&mut rig, 0.0);
    e.set_caret(3, 2);
    rig.frame(&mut e, vec![]);
    let before = top(&e, "line 3");
    reload(&mut e, &added(&note()));
    rig.zoom = 1.5;
    rig.frame(&mut e, vec![]);
    assert!((top(&e, "line 3") - before).abs() < 0.5);
}
