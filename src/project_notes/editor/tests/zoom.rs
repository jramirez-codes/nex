//! The editor's zoom: the text rewraps, the caret keeps its char, the char under the pinch (or
//! the caret, or the top of the view) stays on screen where it was, and a pinch selects and
//! scrolls nothing.

use egui::{Event, Modifiers, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::Rig;

/// A note of short lines, `n` of them, so it scrolls.
fn lines(n: usize) -> Editor {
    Editor::new(&(0..n).map(|i| format!("line number {i}")).collect::<Vec<_>>().join("\n"))
}

fn height(e: &Editor) -> f32 {
    e.layout().unwrap().height
}

/// The screen offset below the top of the view of the char at `pos`.
fn offset_of(e: &Editor, pos: Pos) -> f32 {
    e.layout().unwrap().caret_rect(pos.line, pos.col).min.y - e.scroll.pos
}

#[test]
fn zooming_doubles_the_text_and_wraps_a_long_line_into_more_rows() {
    let mut rig = Rig::new();
    rig.width = 400.0;
    let mut e = Editor::new(&format!("# Title\n\n{}", "word ".repeat(60)));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (h1, rows1) = (height(&e), e.layout().unwrap().row_bounds(2, 0).unwrap().1);
    rig.zoom = 2.0;
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (h2, rows2) = (height(&e), e.layout().unwrap().row_bounds(2, 0).unwrap().1);
    assert!(h2 > h1 * 1.9, "{h1} -> {h2}");
    assert!(rows2 < rows1, "the first row holds fewer chars at twice the size: {rows1} -> {rows2}");
}

#[test]
fn the_caret_keeps_its_line_and_column_through_a_zoom() {
    let mut rig = Rig::new();
    let mut e = lines(20);
    e.set_caret(7, 5);
    rig.frame(&mut e, vec![]);
    for zoom in [2.0, 0.7, 1.0] {
        rig.zoom = zoom;
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.caret(), (7, 5), "at zoom {zoom}");
    }
}

#[test]
fn a_zoom_keeps_the_top_char_at_the_same_screen_height() {
    let mut rig = Rig::new();
    let mut e = lines(200);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    e.scroll.set(900.0);
    rig.frame(&mut e, vec![]);
    let anchor = e.layout().unwrap().at(0.0, e.scroll.pos).unwrap();
    let before = offset_of(&e, anchor);
    for zoom in [1.5, 2.0, 1.0] {
        rig.zoom = zoom;
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let after = offset_of(&e, anchor);
        assert!((after - before).abs() <= 1.0, "zoom {zoom}: {before} -> {after}");
    }
}

#[test]
fn a_zoom_keeps_an_on_screen_caret_where_it_was() {
    let mut rig = Rig::new();
    let mut e = lines(200);
    e.set_caret(30, 0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let at = Pos::new(30, 0);
    let before = offset_of(&e, at);
    assert!((0.0..600.0).contains(&before), "the caret is on screen: {before}");
    rig.zoom = 2.0;
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let after = offset_of(&e, at);
    assert!((after - before).abs() <= 1.0, "{before} -> {after}");
}

fn finger(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
    Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None }
}

#[test]
fn two_fingers_over_the_editor_change_neither_caret_selection_nor_scroll() {
    let mut rig = Rig::new();
    let mut e = lines(200);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    e.scroll.set(300.0);
    rig.frame(&mut e, vec![]);
    let (caret, scroll) = (e.caret(), e.scroll.pos);
    let (a, b) = (Pos2::new(300.0, 300.0), Pos2::new(400.0, 300.0));
    let press = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(a), finger(0, TouchPhase::Start, a), press(a, true)]);
    rig.frame(&mut e, vec![finger(1, TouchPhase::Start, b)]);
    for k in 1..=10 {
        let d = k as f32 * 15.0;
        let (a2, b2) = (Pos2::new(300.0 - d, 300.0 - d), Pos2::new(400.0 + d, 300.0 + d));
        rig.frame(&mut e, vec![finger(0, TouchPhase::Move, a2), finger(1, TouchPhase::Move, b2), Event::PointerMoved(a2)]);
    }
    rig.frame(&mut e, vec![finger(0, TouchPhase::End, a), finger(1, TouchPhase::End, b), press(a, false), Event::PointerGone]);
    for _ in 0..5 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.caret(), caret, "the caret moved");
    assert_eq!(e.copy(), None, "something got selected");
    assert_eq!(e.scroll.pos, scroll, "the view scrolled");
}
