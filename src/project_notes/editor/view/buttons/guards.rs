//! Tests of when a press must not reach a button (a note still scrolling, something drawn over
//! it, a double click), and of the room the buttons take in a narrow pane.

use egui::{Event, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Layout;

/// Many shell blocks: longer than the pane, a Run button on screen wherever it is scrolled.
fn long() -> (Rig, Editor) {
    let mut rig = Rig::new();
    let mut e = Editor::new(&"text\n```sh\nls\n```\n".repeat(60));
    e.set_caret(0, 0);
    rig.calm(&mut e);
    (rig, e)
}

pub(super) fn layout(e: &Editor) -> &Layout {
    &e.view.as_ref().expect("laid out").1
}

pub(super) fn on_screen(e: &Editor, r: Rect) -> Rect {
    r.translate(Vec2::new(layout(e).left, -e.scroll.pos))
}

/// The centre of a Run button in the middle of the pane.
fn a_run(e: &Editor) -> Pos2 {
    (0..layout(e).blocks.len())
        .filter_map(|i| layout(e).run_button(i))
        .map(|r| on_screen(e, r).center())
        .find(|c| c.y > 150.0 && c.y < 450.0)
        .expect("a Run button on screen")
}

pub(super) fn press(pressed: bool, pos: Pos2) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// Frames until nothing has scrolled for a while.
pub(super) fn still(rig: &mut Rig, e: &mut Editor) {
    for _ in 0..80 {
        rig.frame(e, vec![]);
    }
}

fn swipe_up(rig: &mut Rig, e: &mut Editor) {
    let mut at = Pos2::new(200.0, 500.0);
    rig.touch(e, TouchPhase::Start, at);
    for _ in 0..4 {
        at.y -= 75.0;
        rig.touch(e, TouchPhase::Move, at);
    }
    rig.touch(e, TouchPhase::End, at);
    rig.frame(e, vec![]);
}

#[test]
fn a_tap_that_stops_a_fling_runs_nothing() {
    let (mut rig, mut e) = long();
    rig.touch = true;
    swipe_up(&mut rig, &mut e);
    assert!(e.scroll.pan.flinging(&rig.ctx), "no fling");
    let (run, caret) = (a_run(&e), e.caret());
    rig.touch(&mut e, TouchPhase::Start, run);
    rig.touch(&mut e, TouchPhase::End, run);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
    assert_eq!(e.caret(), caret);
    assert!(!e.scroll.pan.flinging(&rig.ctx), "the tap stops it");
    still(&mut rig, &mut e);
    let run = a_run(&e);
    rig.touch(&mut e, TouchPhase::Start, run);
    rig.touch(&mut e, TouchPhase::End, run);
    assert_eq!(rig.ran, ["ls"], "a tap on a still note runs it");
}

#[test]
fn a_click_during_a_wheel_scroll_runs_nothing() {
    let (mut rig, mut e) = long();
    let at = Pos2::new(200.0, 300.0);
    let wheel = Event::MouseWheel { unit: MouseWheelUnit::Line, delta: Vec2::new(0.0, -5.0), modifiers: Modifiers::NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(at), wheel]);
    let was = e.scroll.pos;
    rig.frame(&mut e, vec![]);
    assert!(e.scroll.pos > was, "the wheel still scrolls");
    let run = a_run(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(run), press(true, run), press(false, run)]);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
    still(&mut rig, &mut e);
    let run = a_run(&e);
    rig.click(&mut e, run);
    assert_eq!(rig.ran, ["ls"]);
}

#[test]
fn a_click_during_a_keys_eased_scroll_runs_nothing() {
    let (mut rig, mut e) = long();
    e.scroll.ease_to(900.0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    assert!(e.scroll.pos < e.scroll.target, "easing");
    let run = a_run(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(run), press(true, run), press(false, run)]);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}

/// Scrolls and resizes the note that is reading so that the bar's `name` is over a Run button,
/// and says where.
fn line_up(rig: &mut Rig, e: &mut Editor, name: &str) -> Pos2 {
    let on_bar = |rig: &Rig| rig.ctx.read_response(egui::Id::new("bar").with(name)).expect(name).rect.center();
    // The bar is centred and Run is near the right edge: a pane width that lines them up.
    let lined_up = (220..600).step_by(2).any(|width| {
        rig.width = width as f32;
        rig.frame(e, vec![]);
        rig.frame(e, vec![]);
        let x = on_bar(rig).x;
        (0..layout(e).blocks.len()).filter_map(|i| layout(e).run_button(i)).any(|r| on_screen(e, r).shrink(4.0).x_range().contains(x))
    });
    assert!(lined_up, "{name}: no width puts a Run button under it");
    let at = on_bar(rig);
    let run = (0..layout(e).blocks.len())
        .filter_map(|i| layout(e).run_button(i))
        .map(|r| on_screen(e, r).center())
        .find(|c| c.y > at.y)
        .expect("a Run button below");
    e.scroll.set(e.scroll.pos + run.y - at.y);
    still(rig, e);
    assert_eq!(on_bar(rig), at);
    let under = (0..layout(e).blocks.len()).filter_map(|i| layout(e).run_button(i)).any(|r| on_screen(e, r).contains(at));
    assert!(under, "{name}: no Run button under it");
    at
}

pub(super) fn reading() -> (Rig, Editor) {
    let (mut rig, mut e) = long();
    rig.bar = true;
    e.select_all();
    rig.frame(&mut e, vec![]);
    assert!(e.start_reading());
    rig.frame(&mut e, vec![]);
    e.reading_command(crate::project_notes::editor::reading::ReadCommand::PlayPause);
    still(&mut rig, &mut e);
    (rig, e)
}

/// A note being read, with the Reading bar's `name` over a Run button, and where.
pub(super) fn under_bar(name: &str) -> (Rig, Editor, Pos2) {
    let (mut rig, mut e) = reading();
    let at = line_up(&mut rig, &mut e, name);
    (rig, e, at)
}

#[test]
fn the_reading_bar_over_a_run_button_takes_the_click() {
    let (mut rig, mut e) = reading();
    // (The close button last: it ends the reading.)
    for name in ["faster", "close"] {
        let at = line_up(&mut rig, &mut e, name);
        rig.click(&mut e, at);
        assert!(rig.ran.is_empty(), "{name}: {:?}", rig.ran);
    }
    assert!(e.reading().is_none(), "the click reached Close");
}

#[test]
fn a_double_click_on_run_runs_once() {
    let (mut rig, mut e) = long();
    let run = a_run(&e);
    rig.click(&mut e, run);
    rig.click(&mut e, run);
    rig.click(&mut e, run);
    assert_eq!(rig.ran, ["ls"], "a double or triple click");
    still(&mut rig, &mut e);
    rig.click(&mut e, run);
    assert_eq!(rig.ran, ["ls", "ls"], "a press a moment later runs it again");
}

/// Whether the first block's buttons are in a row of their own above its code.
pub(super) fn own_row(e: &Editor) -> bool {
    layout(e).copy_button(0).bottom() <= layout(e).lines[layout(e).block_code[0].start - 1].top
}

#[test]
fn a_narrow_or_zoomed_pane_keeps_the_code_readable() {
    let text = format!("intro\n```sh\n{}\n```\nafter", "x".repeat(200));
    for zoom in [1.0, 1.5, 2.0, 2.5, 3.0] {
        let mut rig = Rig::new();
        (rig.width, rig.zoom) = (360.0, zoom);
        let mut e = Editor::new(&text);
        e.set_caret(4, 0);
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let lay = layout(&e);
        let copy = lay.copy_button(0);
        assert!(lay.has_buttons(0) && lay.blocks[0].contains_rect(copy), "zoom {zoom}");
        for r in [Some(copy), lay.run_button(0)].into_iter().flatten() {
            assert!(lay.blocks[0].contains_rect(r) && !lay.covers_text(0, r), "zoom {zoom}: {r}");
        }
        // A row of code holds most of the column, or at least a readable piece of it.
        let row = lay.lines[2].galley.as_ref().expect("code").rows[0].rect().width();
        assert!(row >= (100.0 * zoom).min(0.75 * (lay.width - 24.0 * zoom)), "zoom {zoom}: a first row of {row}");
    }
}

#[test]
fn widening_the_pane_moves_the_buttons_up_beside_the_code_once() {
    for zoom in [1.0, 1.5, 2.0, 3.0] {
        let mut rig = Rig::new();
        rig.zoom = zoom;
        let mut e = Editor::new("intro\n```sh\nls\n```\nafter");
        e.set_caret(4, 0);
        let mut rows = Vec::new();
        for width in 200..1000 {
            rig.width = width as f32;
            rig.frame(&mut e, vec![]);
            rows.push(own_row(&e));
        }
        rows.dedup();
        assert!(rows == [true, false] || rows == [false] || rows == [true], "zoom {zoom}: {rows:?}");
    }
}

#[test]
fn a_folder_that_cant_run_code_has_no_run_button_and_keeps_no_room_for_it() {
    let mut rig = Rig::new();
    rig.width = 360.0;
    let text = format!("intro\n```sh\n{}\n```\nafter", "x".repeat(200));
    let mut e = Editor::new(&text);
    e.set_caret(4, 0);
    rig.frame(&mut e, vec![]);
    let width = |e: &Editor| layout(e).lines[2].galley.as_ref().expect("code").rows[0].rect().width();
    let (with, run) = (width(&e), layout(&e).run_button(0).expect("Run").center());
    e.set_can_run(false);
    rig.frame(&mut e, vec![]);
    assert!(layout(&e).run_button(0).is_none() && layout(&e).run_hit(0, true).is_none());
    assert!(width(&e) > with, "{} against {with}", width(&e));
    let at = on_screen(&e, Rect::from_center_size(run, Vec2::ZERO)).center();
    rig.click(&mut e, at);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}
