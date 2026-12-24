//! Tests of the Run and Copy buttons.

use egui::{Event, Modifiers, PointerButton, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Layout;

const NOTE: &str = "intro\n```rust\nlet a = 1;\nlet b = 2;\n```\nafter";
/// Three blocks: shell, rust, and shell without code.
const SHELL: &str = "intro\n```sh\nmake build\nmake test\n```\n```rust\nlet a = 1;\n```\n```sh\n```\nafter";
const COMMANDS: &str = "make build\nmake test";

/// The editor on `text` with the caret on its last line, laid out.
fn rig_on(text: &str) -> (Rig, Editor) {
    let mut rig = Rig::new();
    let mut e = Editor::new(text);
    e.set_caret(text.lines().count() - 1, 0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    (rig, e)
}

/// The editor on [`NOTE`] with the caret in "after", laid out.
fn rig_with_note() -> (Rig, Editor) {
    let (mut rig, mut e) = rig_on(NOTE);
    e.set_caret(5, 2);
    rig.frame(&mut e, vec![]);
    (rig, e)
}

fn layout(e: &Editor) -> &Layout {
    &e.view.as_ref().expect("laid out").1
}

/// Where `r`, in column coordinates, is on screen.
fn on_screen(e: &Editor, r: Rect) -> Rect {
    r.translate(Vec2::new(layout(e).left, -e.scroll.pos))
}

/// The first block's Copy button's centre and the block's, on screen.
fn spots(e: &Editor) -> (Pos2, Pos2) {
    let lay = layout(e);
    (on_screen(e, lay.copy_button(0)).center(), on_screen(e, lay.blocks[0]).center())
}

/// The centres of the first block's Run and Copy buttons.
fn both(e: &Editor) -> (Pos2, Pos2) {
    let run = layout(e).run_button(0).expect("a Run button");
    (on_screen(e, run).center(), spots(e).0)
}

/// Whether a rect like `want` (column coordinates) is among what a frame painted.
fn painted(rig: &Rig, e: &Editor, want: Rect) -> bool {
    let want = on_screen(e, want);
    rig.rects.iter().any(|r| (r.min - want.min).abs().max_elem() < 0.5 && (r.max - want.max).abs().max_elem() < 0.5)
}

/// Whether the first block's Copy button was painted.
fn button_painted(rig: &Rig, e: &Editor) -> bool {
    painted(rig, e, layout(e).copy_button(0))
}

fn press(pressed: bool, pos: Pos2) -> Event {
    Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// Press at `from`, move to `to` and release there, a frame each.
fn drag(rig: &mut Rig, e: &mut Editor, from: Pos2, to: Pos2) {
    rig.frame(e, vec![Event::PointerMoved(from)]);
    rig.frame(e, vec![press(true, from)]);
    rig.frame(e, vec![Event::PointerMoved(to)]);
    rig.frame(e, vec![press(false, to)]);
    rig.frame(e, vec![]);
}

#[test]
fn a_click_copies_the_code_alone_and_leaves_the_caret() {
    let (mut rig, mut e) = rig_with_note();
    let (button, block) = spots(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(block)]);
    let (caret, anchor) = (e.caret(), e.anchor);
    rig.click(&mut e, button);
    assert_eq!(rig.copied, ["let a = 1;\nlet b = 2;"]);
    assert_eq!(e.caret(), caret);
    assert_eq!(e.anchor, anchor);
}

#[test]
fn it_copies_from_a_raw_block_too() {
    let (mut rig, mut e) = rig_with_note();
    e.set_caret(2, 1);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (button, block) = spots(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(block)]);
    rig.click(&mut e, button);
    assert_eq!(rig.copied, ["let a = 1;\nlet b = 2;"]);
    assert_eq!(e.caret(), (2, 1), "the caret stays");
}

#[test]
fn copy_always_shows_on_a_rendered_and_on_a_raw_block() {
    let (mut rig, mut e) = rig_with_note();
    for raw in [false, true] {
        if raw {
            e.set_caret(2, 1);
        }
        rig.touch = false;
        rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(1.0, 1.0))]);
        assert!(button_painted(&rig, &e), "the pointer is away, raw: {raw}");
        let (_, block) = spots(&e);
        rig.frame(&mut e, vec![Event::PointerMoved(block)]);
        assert!(button_painted(&rig, &e), "the pointer is over the block, raw: {raw}");
        rig.touch = true;
        rig.frame(&mut e, vec![Event::PointerGone]);
        assert!(button_painted(&rig, &e), "a touch pane, raw: {raw}");
    }
}

#[test]
fn a_drag_that_starts_on_the_button_scrolls_and_copies_nothing() {
    let mut rig = Rig::new();
    rig.touch = true;
    let mut e = Editor::new(&format!("{}```\nlet a = 1;\n```\n{}", "line\n".repeat(8), "line\n".repeat(60)));
    e.set_caret(0, 0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (button, _) = spots(&e);
    let finger = |phase, pos| Event::Touch { device_id: TouchDeviceId(0), id: TouchId(1), phase, pos, force: None };
    rig.frame(&mut e, vec![finger(TouchPhase::Start, button), Event::PointerMoved(button), press(true, button)]);
    let mut at = button;
    for _ in 0..12 {
        at.y -= 10.0;
        rig.frame(&mut e, vec![finger(TouchPhase::Move, at), Event::PointerMoved(at)]);
    }
    rig.frame(&mut e, vec![finger(TouchPhase::End, at), press(false, at), Event::PointerGone]);
    rig.frame(&mut e, vec![]);
    assert!(rig.copied.is_empty(), "{:?}", rig.copied);
    assert!(e.scroll.pos > 50.0, "the view scrolled: {}", e.scroll.pos);
}

#[test]
fn a_click_on_something_over_the_button_copies_nothing() {
    let (mut rig, mut e) = rig_with_note();
    let (button, _) = spots(&e);
    rig.cover = Some(Rect::from_center_size(button, Vec2::splat(60.0)));
    rig.frame(&mut e, vec![]);
    rig.click(&mut e, button);
    assert!(rig.copied.is_empty(), "{:?}", rig.copied);
}

#[test]
fn copied_never_covers_a_long_first_line() {
    let mut rig = Rig::new();
    let mut e = Editor::new(&format!("intro\n```\n{}\n```\nafter", "x".repeat(200)));
    e.set_caret(4, 0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (button, block) = spots(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(block)]);
    rig.click(&mut e, button);
    let shown = rig.frame(&mut e, vec![]);
    assert_eq!(rig.copied.len(), 1);
    assert!(!shown.iter().any(|t| t == "Copied"), "no room for the label: {shown:?}");
    assert!(button_painted(&rig, &e), "only the check, in the button's square");
}

#[test]
fn copied_shows_for_a_moment() {
    let (mut rig, mut e) = rig_with_note();
    let (button, block) = spots(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(block)]);
    rig.click(&mut e, button);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "Copied"), "{shown:?}");
    for _ in 0..40 {
        rig.frame(&mut e, vec![Event::PointerMoved(Pos2::new(1.0, 1.0))]);
    }
    let shown = rig.frame(&mut e, vec![]);
    assert!(!shown.iter().any(|t| t == "Copied"), "{shown:?}");
}

#[test]
fn run_shows_on_shell_blocks_with_code_only() {
    let (mut rig, mut e) = rig_on(SHELL);
    let shown = rig.frame(&mut e, vec![]);
    let lay = layout(&e);
    let runs: Vec<bool> = (0..3).map(|i| lay.run_button(i).is_some()).collect();
    assert_eq!(runs, [true, false, false]);
    assert!(painted(&rig, &e, lay.run_button(0).expect("Run")));
    assert_eq!(shown.iter().filter(|t| *t == "Run").count(), 1, "{shown:?}");
}

#[test]
fn a_click_on_run_gives_its_commands_once() {
    let (mut rig, mut e) = rig_on(SHELL);
    let (run, _) = both(&e);
    let (caret, anchor) = (e.caret(), e.anchor);
    rig.click(&mut e, run);
    rig.frame(&mut e, vec![]);
    assert_eq!(rig.ran, [COMMANDS]);
    assert!(rig.copied.is_empty(), "{:?}", rig.copied);
    assert_eq!((e.caret(), e.anchor), (caret, anchor));
}

#[test]
fn a_click_on_copy_of_a_shell_block_runs_nothing() {
    let (mut rig, mut e) = rig_on(SHELL);
    let (_, copy) = both(&e);
    rig.click(&mut e, copy);
    assert_eq!(rig.copied, [COMMANDS]);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}

#[test]
fn a_press_released_elsewhere_does_nothing() {
    let (mut rig, mut e) = rig_on(SHELL);
    let (run, copy) = both(&e);
    for (from, to) in [(run, run + Vec2::new(0.0, 120.0)), (run, copy), (copy, run)] {
        drag(&mut rig, &mut e, from, to);
        assert!(rig.ran.is_empty() && rig.copied.is_empty(), "{from} to {to}: {:?} {:?}", rig.ran, rig.copied);
    }
    // By finger the two are near enough to cross within a click's slop.
    rig.touch = true;
    let lay = layout(&e);
    let (r, c) = (lay.run_button(0).expect("Run"), lay.copy_button(0));
    let (from, to) = (on_screen(&e, r).right_center() + Vec2::new(1.0, 0.0), on_screen(&e, c).left_center() - Vec2::new(1.0, 0.0));
    assert!(to.x - from.x < 6.0, "{from} {to}");
    drag(&mut rig, &mut e, from, to);
    assert!(rig.ran.is_empty() && rig.copied.is_empty(), "{:?} {:?}", rig.ran, rig.copied);
}

#[test]
fn a_change_under_the_press_runs_nothing() {
    let (mut rig, mut e) = rig_on(SHELL);
    let (run, _) = both(&e);
    rig.frame(&mut e, vec![Event::PointerMoved(run)]);
    rig.frame(&mut e, vec![press(true, run)]);
    e.set_text(&SHELL.replace("make test", "make ship"));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![press(false, run)]);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}

#[test]
fn nothing_runs_under_something_else() {
    let (mut rig, mut e) = rig_on(SHELL);
    let (run, _) = both(&e);
    rig.cover = Some(Rect::from_center_size(run, Vec2::splat(60.0)));
    rig.frame(&mut e, vec![]);
    rig.click(&mut e, run);
    assert!(rig.ran.is_empty(), "{:?}", rig.ran);
}

#[test]
fn the_buttons_never_cover_text_or_each_other() {
    let text = format!("intro\n```sh\n{}\nls\n```\nafter", "x".repeat(200));
    for width in [360.0, 800.0] {
        for zoom in [0.7, 1.0, 2.0] {
            for caret in [(4, 0), (2, 3)] {
                let mut rig = Rig::new();
                (rig.width, rig.zoom) = (width, zoom);
                let mut e = Editor::new(&text);
                e.set_caret(caret.0, caret.1);
                rig.frame(&mut e, vec![]);
                rig.frame(&mut e, vec![]);
                let lay = layout(&e);
                let (run, copy) = (lay.run_button(0).expect("Run"), lay.copy_button(0));
                let at = format!("width {width}, zoom {zoom}, caret {caret:?}");
                for r in [run, copy] {
                    assert!(!lay.covers_text(0, r), "over text: {at}");
                    assert!(lay.blocks[0].contains_rect(r), "outside the block: {at}");
                }
                assert!(run.right() < copy.left(), "overlapping: {at}");
                assert!(lay.run_hit(0, true).expect("Run").right() <= lay.copy_hit(0, true).left() + 0.01, "{at}");
            }
        }
    }
}

#[test]
fn hovering_and_copying_move_no_line() {
    let (mut rig, mut e) = rig_on(SHELL);
    let places = |e: &Editor| layout(e).lines.iter().map(|v| (v.top, v.height)).collect::<Vec<_>>();
    let before = places(&e);
    let (run, copy) = both(&e);
    for at in [run, copy] {
        rig.frame(&mut e, vec![Event::PointerMoved(at)]);
        assert_eq!(places(&e), before);
    }
    rig.click(&mut e, copy);
    assert_eq!(rig.copied.len(), 1);
    assert_eq!(places(&e), before);
}

#[test]
fn by_touch_a_tap_runs_once_and_a_drag_scrolls() {
    let (mut rig, mut e) = rig_on(&format!("{}```sh\nls\n```\n{}end", "line\n".repeat(8), "line\n".repeat(60)));
    rig.touch = true;
    e.set_caret(0, 0);
    // (A press just after the note jumped there would not count.)
    for _ in 0..4 {
        rig.frame(&mut e, vec![]);
    }
    let (run, _) = both(&e);
    rig.touch(&mut e, TouchPhase::Start, run);
    rig.touch(&mut e, TouchPhase::End, run);
    rig.frame(&mut e, vec![]);
    assert_eq!(rig.ran, ["ls"]);
    let (mut at, _) = both(&e);
    rig.touch(&mut e, TouchPhase::Start, at);
    for _ in 0..12 {
        at.y -= 10.0;
        rig.touch(&mut e, TouchPhase::Move, at);
    }
    rig.touch(&mut e, TouchPhase::End, at);
    rig.frame(&mut e, vec![]);
    assert_eq!(rig.ran, ["ls"]);
    assert!(e.scroll.pos > 50.0, "the view scrolled: {}", e.scroll.pos);
}

/// A shell block inside a list item, its fences indented with it.
const IN_LIST: &str = "- item\n\n  ```sh\n  cat <<EOF\n    a\n  EOF\n  ```\nafter";
const IN_LIST_CODE: &str = "cat <<EOF\n  a\nEOF";

#[test]
fn run_on_a_block_in_a_list_leaves_off_the_fences_indentation() {
    let (mut rig, mut e) = rig_on(IN_LIST);
    let (run, _) = both(&e);
    rig.click(&mut e, run);
    assert_eq!(rig.ran, [IN_LIST_CODE]);
}

#[test]
fn copy_on_a_block_in_a_list_leaves_off_the_fences_indentation() {
    let (mut rig, mut e) = rig_on(IN_LIST);
    let (_, copy) = both(&e);
    rig.click(&mut e, copy);
    assert_eq!(rig.copied, [IN_LIST_CODE]);
}
