//! The mouse and the finger: clicks, taps, drags, long presses.

use egui::{Event, Key, PointerButton, Pos2, TouchPhase};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::{CTRL, NONE, NOTE, Rig, laid_out, layout_of};

#[test]
fn a_click_ticks_a_box_and_leaves_the_caret() {
    let mut rig = Rig::new();
    let mut e = Editor::new(NOTE);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (lay, scroll) = (&e.view.as_ref().expect("laid out").1, e.scroll.pos);
    let boxed = lay.lines[3].checkbox().expect("a rendered task has a box");
    let at = Pos2::new(boxed.center().x + lay.left, boxed.center().y - scroll);
    rig.click(&mut e, at);
    assert_eq!(e.text(), "# Title\n\nSome **bold** text\n- [x] task");
    assert!(rig.edited, "the frame reported it");
    assert_eq!(e.caret(), (0, 0));
    assert!(e.take_changed());
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "# "), "the same marker still shows: {shown:?}");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), NOTE, "undone");
}

#[test]
fn a_click_places_the_caret_and_a_drag_selects() {
    let mut rig = Rig::new();
    let mut e = Editor::new("first line\nsecond line");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let lay = &e.view.as_ref().expect("laid out").1;
    let v = &lay.lines[1];
    let y = v.top + v.height / 2.0;
    let (from, to) = (Pos2::new(lay.left + 2.0, y), Pos2::new(lay.left + 400.0, y));
    let down = |pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(from)]);
    rig.frame(&mut e, vec![down(from)]);
    assert_eq!(e.caret(), (1, 0));
    rig.frame(&mut e, vec![Event::PointerMoved(to)]);
    assert_eq!(e.caret(), (1, 11));
    assert_eq!(e.copy().as_deref(), Some("second line"));
}

fn long_note() -> Editor {
    Editor::new(&(0..80).map(|i| format!("line number {i}")).collect::<Vec<_>>().join("\n"))
}

#[test]
fn a_finger_drag_scrolls_and_a_mouse_drag_selects() {
    let mut rig = Rig::new();
    let mut e = long_note();
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (from, to) = (Pos2::new(300.0, 400.0), Pos2::new(300.0, 100.0));
    rig.touch(&mut e, TouchPhase::Start, from);
    for k in 1..=10 {
        rig.touch(&mut e, TouchPhase::Move, from + (to - from) * (k as f32 / 10.0));
    }
    rig.touch(&mut e, TouchPhase::End, to);
    for _ in 0..5 {
        rig.frame(&mut e, vec![]);
    }
    assert!(e.scroll.pos > 100.0, "scrolled to {}", e.scroll.pos);
    assert_eq!(e.copy(), None, "no selection");
    assert_eq!(e.caret(), (0, 0), "the caret didn't move");

    let mut rig = Rig::new();
    let mut e = long_note();
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let down = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(from)]);
    rig.frame(&mut e, vec![down(from, true)]);
    rig.frame(&mut e, vec![Event::PointerMoved(to)]);
    assert!(e.copy().is_some(), "the mouse selects");
}

#[test]
fn a_tap_places_the_caret_and_a_long_press_takes_a_word() {
    let mut rig = Rig::new();
    let mut e = Editor::new("alpha beta gamma\nsecond line");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let y = lay.lines[1].top + 4.0 - e.scroll.pos;
    let x = lay.left + 3.0;
    rig.touch(&mut e, TouchPhase::Start, Pos2::new(x, y));
    rig.touch(&mut e, TouchPhase::End, Pos2::new(x, y));
    rig.frame(&mut e, vec![]);
    assert_eq!(e.caret(), (1, 0), "a tap");
    assert_eq!(e.copy(), None);
    // Hold on "beta": 6..10 of the first line.
    let lay = layout_of(&e);
    let at = Pos2::new(lay.left + lay.caret_rect(0, 7).min.x, lay.lines[0].top + 4.0 - e.scroll.pos);
    rig.touch(&mut e, TouchPhase::Start, at);
    for _ in 0..40 {
        rig.time += 0.05;
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.copy().as_deref(), Some("beta"));
}

#[test]
fn a_drag_selects_what_it_was_over_and_the_text_stays_under_it() {
    let link = "see [Docs](https://example.com/a/long/address) now";
    // The text, where it is pressed and dragged to, and what that selects.
    for (text, from, to, want) in [
        ("some **bold** word", 1, 11, "ome **bold**"),
        ("some **bold** word", 9, 16, "ld** wo"),
        ("some **bold** word", 16, 8, "old** wo"),
        (link, 1, 8, "ee [Doc"),
        ("go -> on `x` end", 1, 11, "o -> on `x`"),
    ] {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, &format!("{text}\nend"), 1);
        let lay = layout_of(&e);
        let spot = |col: usize| Pos2::new(lay.left + lay.caret_rect(0, col).min.x, lay.lines[0].top + 10.0);
        let (a, b) = (spot(from), spot(to));
        let shown = |e: &Editor| layout_of(e).lines[0].galley.as_ref().expect("text").text().to_owned();
        let before = shown(&e);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
        rig.frame(&mut e, vec![Event::PointerMoved(a), button(a, true)]);
        for k in 1..=8 {
            rig.frame(&mut e, vec![Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]);
            assert_eq!(shown(&e), before, "{text:?} while dragging");
        }
        for _ in 0..5 {
            rig.frame(&mut e, vec![]);
        }
        assert_eq!(e.copy().as_deref(), Some(want), "{text:?} held still");
        assert_eq!(shown(&e), before);
        rig.frame(&mut e, vec![button(b, false)]);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.copy().as_deref(), Some(want), "{text:?} released");
        assert_eq!(shown(&e) != before, to != 16, "{text:?}: released, the syntax beside the caret shows");
    }
}

#[test]
fn a_held_finger_selects_by_words_over_still_text() {
    let mut rig = Rig::new();
    rig.touch = true;
    let (mut e, _) = laid_out(&mut rig, "some **bold** word\nend", 1);
    let lay = layout_of(&e);
    let spot = |col: usize| Pos2::new(lay.left + lay.caret_rect(0, col).min.x + 1.0, lay.lines[0].top + 10.0);
    let (a, b) = (spot(1), spot(9));
    let shown = |e: &Editor| layout_of(e).lines[0].galley.as_ref().expect("text").text().to_owned();
    rig.touch(&mut e, TouchPhase::Start, a);
    for _ in 0..40 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.copy().as_deref(), Some("some"));
    for k in 1..=8 {
        rig.touch(&mut e, TouchPhase::Move, a + (b - a) * (k as f32 / 8.0));
    }
    for _ in 0..5 {
        rig.frame(&mut e, vec![]);
        assert_eq!(shown(&e), "some bold word");
    }
    assert_eq!(e.copy().as_deref(), Some("some **bold"));
    rig.touch(&mut e, TouchPhase::End, b);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.copy().as_deref(), Some("some **bold"));
    assert_eq!(shown(&e), "some **bold** word");
}
