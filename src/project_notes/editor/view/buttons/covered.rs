//! Tests: a button that something was on top of, and a press that was for something else.

use egui::{Event, Pos2, Rect, TouchPhase};

use super::guards::{layout, on_screen, press, reading, still, under_bar};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::reading::ReadCommand;
use crate::project_notes::editor::tests::Rig;
use crate::ui::overlays::painted;

const ONE: &str = "```sh\necho one\n```\n";

fn settled(touch: bool) -> (Rig, Editor, Pos2) {
    let (mut rig, mut e) = (Rig::new(), Editor::new(ONE));
    rig.touch = touch;
    still(&mut rig, &mut e);
    let at = on_screen(&e, layout(&e).run_button(0).expect("Run")).center();
    (rig, e, at)
}

/// A click or a tap.
fn hit(rig: &mut Rig, e: &mut Editor, at: Pos2) {
    if rig.touch {
        rig.touch(e, TouchPhase::Start, at);
        rig.touch(e, TouchPhase::End, at);
    } else {
        rig.click(e, at);
    }
}

fn runs_once_calm(rig: &mut Rig, e: &mut Editor, at: Pos2) {
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
    still(rig, e);
    hit(rig, e, at);
    assert_eq!(rig.ran, ["echo one"], "an ordinary press on a calm button");
}

#[test]
fn a_second_click_on_the_bar_that_the_first_one_ended_runs_nothing() {
    let (mut rig, mut e, at) = under_bar("close");
    rig.click(&mut e, at);
    assert!(e.reading().is_none(), "the first click reached Close");
    rig.click(&mut e, at);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}

#[test]
fn a_bar_closed_without_a_press_leaves_the_button_under_it_waiting() {
    for touch in [false, true] {
        let (mut rig, mut e, at) = under_bar("close");
        rig.touch = touch;
        if !touch {
            rig.frame(&mut e, vec![Event::PointerMoved(at)]);
        }
        still(&mut rig, &mut e);
        e.reading_command(ReadCommand::Stop);
        rig.frame(&mut e, vec![]);
        hit(&mut rig, &mut e, at);
        assert!(rig.ran.is_empty(), "touch {touch}: {:?}", rig.ran);
    }
}

#[test]
fn a_click_on_something_over_a_run_button_and_one_as_it_goes_run_nothing() {
    for touch in [false, true] {
        let (mut rig, mut e, at) = settled(touch);
        rig.cover = Some(Rect::from_center_size(at, egui::vec2(120.0, 60.0)));
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        hit(&mut rig, &mut e, at);
        // It fades, and lets this one through.
        rig.cover = None;
        hit(&mut rig, &mut e, at);
        runs_once_calm(&mut rig, &mut e, at);
    }
}

#[test]
fn a_button_uncovered_without_a_press_starts_its_calm_time_over() {
    for (touch, hovering) in [(false, false), (false, true), (true, false)] {
        let (mut rig, mut e, at) = settled(touch);
        // Over the button only in part, and away from where the pointer is.
        rig.cover = Some(Rect::from_center_size(at + egui::vec2(12.0, 0.0), egui::vec2(20.0, 60.0)));
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, if hovering { vec![Event::PointerMoved(at + egui::vec2(10.0, 0.0))] } else { vec![] });
        // Nothing repaints for a while, and a key closes it.
        rig.time += 5.0;
        rig.cover = None;
        rig.frame(&mut e, vec![]);
        hit(&mut rig, &mut e, at);
        assert!(rig.ran.is_empty(), "touch {touch}, hovering {hovering}: {:?}", rig.ran);
        runs_once_calm(&mut rig, &mut e, at);
    }
}

#[test]
fn two_presses_in_one_frame_run_nothing() {
    let (mut rig, mut e, at) = under_bar("close");
    let click = |p| [press(true, p), press(false, p)];
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    rig.frame(&mut e, [click(at), click(at)].concat());
    rig.frame(&mut e, vec![]);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
    // Somewhere else and then Run.
    let (mut rig, mut e, at) = settled(false);
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    rig.frame(&mut e, [click(Pos2::new(5.0, 500.0)), click(at)].concat());
    rig.frame(&mut e, vec![]);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}

#[test]
fn a_finger_that_only_closes_the_edit_menu_runs_and_copies_nothing() {
    // A selection, and a long press's menu with nothing selected.
    for select in [true, false] {
        let (mut rig, mut e, run) = settled(true);
        let copy = on_screen(&e, layout(&e).copy_button(0)).center();
        for at in [run, copy] {
            if select {
                e.select_all();
            } else {
                let blank = Pos2::new(100.0, 400.0);
                rig.touch(&mut e, TouchPhase::Start, blank);
                for _ in 0..30 {
                    rig.frame(&mut e, vec![]);
                }
                rig.touch(&mut e, TouchPhase::End, blank);
            }
            still(&mut rig, &mut e);
            assert!(e.selection_rect().is_some(), "select {select}: no menu");
            hit(&mut rig, &mut e, at);
            assert!(e.selection_rect().is_none(), "select {select}: the menu stays");
            // The second tap of a double tap.
            hit(&mut rig, &mut e, at);
            assert!(rig.ran.is_empty() && rig.copied.is_empty(), "select {select}: {:?} {:?}", rig.ran, rig.copied);
            still(&mut rig, &mut e);
        }
        hit(&mut rig, &mut e, run);
        assert_eq!(rig.ran, ["echo one"]);
    }
}

#[test]
fn the_mouse_runs_a_block_with_text_selected() {
    let (mut rig, mut e, at) = settled(false);
    e.select_all();
    still(&mut rig, &mut e);
    hit(&mut rig, &mut e, at);
    assert_eq!(rig.ran, ["echo one"]);
}

#[test]
fn a_right_click_on_something_else_and_a_window_that_came_and_went_count_too() {
    // A right click on what is over the note, away from the button: it closes.
    let (mut rig, mut e, at) = settled(false);
    let away = Pos2::new(100.0, 400.0);
    rig.cover = Some(Rect::from_center_size(away, egui::vec2(60.0, 60.0)));
    rig.frame(&mut e, vec![Event::PointerMoved(away)]);
    rig.frame(&mut e, vec![]);
    let right = |pressed| Event::PointerButton { pos: away, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() };
    rig.frame(&mut e, vec![right(true)]);
    rig.cover = None;
    rig.frame(&mut e, vec![right(false)]);
    hit(&mut rig, &mut e, at);
    runs_once_calm(&mut rig, &mut e, at);

    // Over the button and gone again while it is held down.
    let (mut rig, mut e, at) = settled(false);
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    rig.frame(&mut e, vec![press(true, at)]);
    rig.cover = Some(Rect::from_center_size(at, egui::vec2(60.0, 60.0)));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    rig.cover = None;
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![press(false, at)]);
    runs_once_calm(&mut rig, &mut e, at);
}

#[test]
fn a_finger_held_long_on_run_runs_nothing() {
    let (mut rig, mut e, at) = settled(true);
    rig.touch(&mut e, TouchPhase::Start, at);
    for _ in 0..30 {
        rig.frame(&mut e, vec![]);
    }
    rig.touch(&mut e, TouchPhase::End, at);
    runs_once_calm(&mut rig, &mut e, at);
}

#[test]
fn a_toast_that_goes_while_nothing_repaints_or_shrinks_off_the_button_leaves_it_waiting() {
    let (mut rig, mut e, at) = settled(false);
    // As `painted`'s callers do, after the note each frame.
    let toast = |rig: &mut Rig, e: &mut Editor, rect: Rect| {
        painted::note(&rig.ctx, "toast", rect);
        rig.frame(e, vec![]);
    };
    let over = Rect::from_center_size(at, egui::vec2(200.0, 40.0));
    toast(&mut rig, &mut e, over);
    toast(&mut rig, &mut e, over);
    hit(&mut rig, &mut e, at);
    assert!(rig.ran.is_empty(), "under it: {:?}", rig.ran);
    toast(&mut rig, &mut e, over);
    // It expires: that frame, and the one it asked for. Then nothing for a long while.
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    rig.time += 60.0;
    hit(&mut rig, &mut e, at);
    assert_eq!(rig.ran, ["echo one"], "it went long ago");

    let (mut rig, mut e, at) = settled(false);
    let over = Rect::from_center_size(at, egui::vec2(200.0, 40.0));
    for _ in 0..10 {
        toast(&mut rig, &mut e, over);
    }
    // A shorter one takes its place, clear of the button.
    let away = Rect::from_center_size(at + egui::vec2(0.0, 300.0), egui::vec2(60.0, 40.0));
    toast(&mut rig, &mut e, away);
    toast(&mut rig, &mut e, away);
    hit(&mut rig, &mut e, at);
    assert!(rig.ran.is_empty(), "just uncovered: {:?}", rig.ran);
    for _ in 0..10 {
        toast(&mut rig, &mut e, away);
    }
    hit(&mut rig, &mut e, at);
    assert_eq!(rig.ran, ["echo one"], "beside it, an ordinary press");
}

#[test]
fn a_finger_presses_the_buttons_of_a_note_being_read() {
    let (mut rig, mut e) = reading();
    rig.touch = true;
    still(&mut rig, &mut e);
    assert!(e.selection_rect().is_some(), "a reading keeps its selection");
    // Clear of the bar, at the bottom.
    let seen = Rect::from_min_max(Pos2::ZERO, Pos2::new(rig.width, 400.0));
    let on = |rect: Option<Rect>| rect.map(|r| on_screen(&e, r)).filter(|r| seen.contains_rect(*r)).map(|r| r.center());
    let blocks = 0..layout(&e).blocks.len();
    let copy = blocks.clone().find_map(|b| on(Some(layout(&e).copy_button(b)))).expect("a Copy button in sight");
    let run = blocks.clone().find_map(|b| on(layout(&e).run_button(b))).expect("a Run button in sight");
    hit(&mut rig, &mut e, copy);
    assert_eq!(rig.copied.len(), 1);
    still(&mut rig, &mut e);
    hit(&mut rig, &mut e, run);
    assert_eq!(rig.ran.len(), 1);
    assert!(e.reading().is_some(), "still being read");
}

#[test]
fn a_tap_on_a_toast_beside_a_run_button_is_not_the_buttons() {
    let (mut rig, mut e, at) = settled(true);
    let button = on_screen(&e, layout(&e).run_button(0).expect("Run"));
    // Its lower edge is where the button starts; a finger's button reaches further up.
    let toast = Rect::from_min_max(Pos2::new(at.x - 100.0, button.top() - 40.0), Pos2::new(at.x + 100.0, button.top()));
    let tap = |rig: &mut Rig, e: &mut Editor, at: Pos2, toast: Option<Rect>| {
        for phase in [TouchPhase::Start, TouchPhase::End] {
            toast.into_iter().for_each(|r| painted::note(&rig.ctx, "toast", r));
            rig.touch(e, phase, at);
        }
    };
    let edge = Pos2::new(at.x, button.top() - 3.0);
    tap(&mut rig, &mut e, edge, Some(toast));
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
    still(&mut rig, &mut e);
    tap(&mut rig, &mut e, edge, None);
    assert_eq!(rig.ran, ["echo one"], "with no toast there it is the button's");
}

#[test]
fn a_button_that_comes_into_the_pane_waits() {
    let (mut rig, mut e) = (Rig::new(), Editor::new(&format!("{}{ONE}", "line\n".repeat(60))));
    still(&mut rig, &mut e);
    let shown = |e: &Editor| e.buttons.shown.iter().map(|s| s.covered).collect::<Vec<_>>();
    assert!(!shown(&e).is_empty() && shown(&e).iter().all(|c| *c), "out of sight: {:?}", shown(&e));
    e.scroll.set(f32::MAX);
    rig.frame(&mut e, vec![]);
    let at = on_screen(&e, layout(&e).run_button(0).expect("Run")).center();
    hit(&mut rig, &mut e, at);
    runs_once_calm(&mut rig, &mut e, at);
}
