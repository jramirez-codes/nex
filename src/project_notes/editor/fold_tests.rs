//! Folding in the whole editor: the arrows, what they hide, and the caret and edits around it.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::Rig;
use crate::project_notes::editor::view::Layout;

const NOTE: &str = "# One\nalpha\n## Two\nbeta\n# Three\n- item\n  - child\n  - [ ] task\n- last";
const NONE: Modifiers = Modifiers::NONE;

fn open(text: &str, line: usize, col: usize) -> (Rig, Editor) {
    let (mut rig, mut e) = (Rig::new(), Editor::new(text));
    e.set_caret(line, col);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    (rig, e)
}

fn lay(e: &Editor) -> &Layout {
    e.layout().expect("laid out")
}

/// The lines that take room.
fn shown(e: &Editor) -> Vec<usize> {
    lay(e).lines.iter().enumerate().filter(|(_, v)| !v.hidden).map(|(i, _)| i).collect()
}

fn on_screen(e: &Editor, at: Pos2) -> Pos2 {
    at + Vec2::new(lay(e).left, -e.scroll.pos)
}

fn click_arrow(rig: &mut Rig, e: &mut Editor, line: usize) {
    let at = on_screen(e, lay(e).fold_arrow(line).expect("an arrow").center());
    rig.click(e, at);
}

#[test]
fn a_heading_folds_to_the_next_of_its_level_and_opens_again() {
    let (mut rig, mut e) = open(NOTE, 8, 6);
    let before = lay(&e).height;
    click_arrow(&mut rig, &mut e, 0);
    assert_eq!(shown(&e), [0, 4, 5, 6, 7, 8]);
    assert!(lay(&e).height < before);
    assert_eq!(e.text(), NOTE, "folding is no edit");
    assert!(!e.take_changed());
    assert_eq!(e.caret(), (8, 6), "the caret stays");
    click_arrow(&mut rig, &mut e, 0);
    assert_eq!(shown(&e), (0..9).collect::<Vec<_>>());
    assert_eq!(lay(&e).height, before);
}

#[test]
fn a_list_item_folds_its_children_and_only_what_has_some_has_an_arrow() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    let arrows: Vec<usize> = (0..9).filter(|l| lay(&e).fold_arrow(*l).is_some()).collect();
    assert_eq!(arrows, [0, 2, 4, 5]);
    click_arrow(&mut rig, &mut e, 5);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4, 5, 8]);
}

#[test]
fn the_dots_after_a_folded_line_open_it() {
    let (mut rig, mut e) = open(NOTE, 8, 6);
    assert!(lay(&e).fold_dots(2).is_none(), "only when folded");
    click_arrow(&mut rig, &mut e, 2);
    let texts = rig.frame(&mut e, vec![]);
    assert!(texts.iter().any(|t| t == "…"), "{texts:?}");
    let dots = on_screen(&e, lay(&e).fold_dots(2).expect("dots").center());
    rig.click(&mut e, dots);
    assert_eq!(shown(&e).len(), 9);
}

#[test]
fn folding_over_the_caret_puts_it_on_the_folded_line() {
    let (mut rig, mut e) = open(NOTE, 3, 2);
    click_arrow(&mut rig, &mut e, 0);
    assert_eq!(e.caret(), (0, 5));
    assert_eq!(shown(&e), [0, 4, 5, 6, 7, 8]);
}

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
fn a_fold_stays_with_its_line_through_edits_and_undo() {
    let (mut rig, mut e) = open(NOTE, 4, 0);
    click_arrow(&mut rig, &mut e, 5);
    e.insert_text("new\n");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4, 5, 6, 9]);
    let command =
        if cfg!(target_os = "macos") { Modifiers { command: true, mac_cmd: true, ..NONE } } else { Modifiers { ctrl: true, command: true, ..NONE } };
    e.key(Key::Z, command);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), NOTE);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4, 5, 8]);
}

#[test]
fn enter_on_a_folded_heading_opens_it() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.caret(), (1, 0));
    assert_eq!(shown(&e).len(), 10);
}

#[test]
fn delete_at_the_end_of_a_folded_line_opens_it() {
    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::Delete, NONE);
    rig.frame(&mut e, vec![]);
    assert!(e.text().starts_with("# Onealpha\n"));
    assert_eq!(shown(&e).len(), 8);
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
fn a_tap_folds_on_a_touch_pane() {
    let (mut rig, mut e) = open(NOTE, 8, 6);
    rig.touch = true;
    rig.width = 360.0;
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let at = on_screen(&e, lay(&e).fold_arrow(0).expect("an arrow").center());
    assert!(at.x > 5.0, "on the pane: {at:?}");
    rig.click(&mut e, at);
    assert_eq!(shown(&e), [0, 4, 5, 6, 7, 8]);
}

#[test]
fn hovering_a_line_takes_no_room() {
    let (mut rig, mut e) = open(NOTE, 8, 6);
    let tops: Vec<f32> = lay(&e).lines.iter().map(|v| v.top).collect();
    let over = on_screen(&e, Pos2::new(40.0, lay(&e).lines[2].top + 4.0));
    rig.frame(&mut e, vec![Event::PointerMoved(over)]);
    assert_eq!(e.hover_line, Some(2));
    assert_eq!(lay(&e).lines.iter().map(|v| v.top).collect::<Vec<_>>(), tops);
}

#[test]
fn in_a_narrow_pane_the_arrow_takes_the_place_of_the_headings_marker() {
    let (mut rig, mut e) = open(NOTE, 2, 5);
    rig.width = 500.0;
    let away = Event::PointerMoved(Pos2::new(1.0, 599.0));
    rig.frame(&mut e, vec![away]);
    let marker = |texts: &[String]| texts.iter().any(|t| t == "## ");
    assert!(marker(&rig.frame(&mut e, vec![])), "the caret's heading shows its marker");
    let over = on_screen(&e, Pos2::new(40.0, lay(&e).lines[2].top + 4.0));
    rig.frame(&mut e, vec![Event::PointerMoved(over)]);
    assert!(!marker(&rig.frame(&mut e, vec![])), "hovered, the arrow is there instead");
    click_arrow(&mut rig, &mut e, 2);
    assert!(lay(&e).lines[3].hidden);
    click_arrow(&mut rig, &mut e, 2);
    e.set_caret(2, 1);
    assert!(marker(&rig.frame(&mut e, vec![])), "not while the caret is in the marker");
    assert!(lay(&e).fold_arrow(2).is_none());
}

#[test]
fn deleting_a_folded_section_folds_nothing_else() {
    let (mut rig, mut e) = open("# a\nb\n# c\nd", 2, 0);
    click_arrow(&mut rig, &mut e, 0);
    (e.anchor, e.caret) = (Some(Pos::new(0, 0)), Pos::new(2, 0));
    e.key(Key::Delete, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "# c\nd");
    assert_eq!(shown(&e), [0, 1]);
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
fn the_arrow_and_the_dots_stay_in_the_pane_at_any_zoom() {
    let text = format!("# {0}\nx\n- {0}\n  - y\nend", "word ".repeat(30).trim_end());
    for width in [360.0, 800.0] {
        for zoom in [0.5, 1.0, 1.7, 3.0, 5.0] {
            let (mut rig, mut e) = (Rig::new(), Editor::new(&text));
            (rig.width, rig.zoom, rig.touch) = (width, zoom, true);
            e.set_caret(4, 0);
            rig.frame(&mut e, vec![]);
            e.toggle_fold(2);
            e.toggle_fold(0);
            rig.frame(&mut e, vec![]);
            let inside = |r: egui::Rect| r.left() + lay(&e).left >= 0.0 && r.right() + lay(&e).left <= width;
            let arrow = lay(&e).fold_arrow(0).expect("an arrow");
            assert!(inside(arrow) && arrow.width() >= 5.0 && arrow.right() < 0.0, "{arrow:?} in {width} at {zoom}");
            let dots = lay(&e).fold_dots(0).expect("dots");
            assert!(inside(dots), "{dots:?} in {width} at {zoom}");
            e.toggle_fold(0);
            rig.frame(&mut e, vec![]);
            let (arrow, dots) = (lay(&e).fold_arrow(2).expect("an arrow"), lay(&e).fold_dots(2).expect("dots"));
            assert!(arrow.left() + lay(&e).left >= 0.0 && dots.right() + lay(&e).left <= width, "{arrow:?} {dots:?} in {width} at {zoom}");
        }
    }
}

#[test]
fn keys_after_an_edit_in_the_same_frame_know_the_folds() {
    let (mut rig, mut e) = open("x\n# A\nb", 0, 1);
    click_arrow(&mut rig, &mut e, 1);
    e.key(Key::Enter, NONE);
    e.key(Key::Delete, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "x\n# A\nb");
    assert_eq!(shown(&e), [0, 1], "the fold is still closed");

    let (mut rig, mut e) = open(NOTE, 0, 5);
    click_arrow(&mut rig, &mut e, 0);
    e.insert_text("s");
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret().0, 4, "past what is folded");
    e.insert_text("s");
    e.key(Key::ArrowUp, NONE);
    assert_eq!(e.caret().0, 0);
    e.insert_text("s");
    e.key(Key::ArrowRight, NONE);
    assert_eq!(e.caret(), (4, 0));
    rig.frame(&mut e, vec![]);
    assert!(lay(&e).lines[1].hidden);
}

#[test]
fn tab_with_everything_selected_opens_the_fold_it_edits_in() {
    for (text, mods, after) in [("# A\n- w\n- x", NONE, "# A\n- w\n  - x"), ("# A\n- y\n  - x", Modifiers::SHIFT, "# A\n- y\n- x")] {
        let (mut rig, mut e) = open(text, 0, 3);
        click_arrow(&mut rig, &mut e, 0);
        e.select_all();
        rig.frame(&mut e, vec![]);
        assert_eq!(shown(&e), [0]);
        e.key(Key::Tab, mods);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.text(), after);
        assert_eq!(shown(&e).len(), text.lines().count(), "the edited line is in sight");
    }
}

#[test]
fn folds_come_back_when_a_code_block_above_them_is_closed() {
    let (mut rig, mut e) = open("# A\n\n# B\nb\n# C\n- c\n  - d", 1, 0);
    click_arrow(&mut rig, &mut e, 2);
    click_arrow(&mut rig, &mut e, 5);
    assert_eq!(shown(&e), [0, 1, 2, 4, 5]);
    e.insert_text("```");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e).len(), 7, "code folds nothing");
    assert!((0..7).all(|l| lay(&e).fold_arrow(l).is_none() || l == 0));
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    e.insert_text("```");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 5, 6], "folded again, a line lower");
}

#[test]
fn a_line_put_in_at_the_end_of_a_folded_section_is_in_sight() {
    let start = |rig: &mut Rig| {
        let mut e = Editor::new("# A\na\n# B\nb");
        rig.frame(&mut e, vec![]);
        click_arrow(rig, &mut e, 0);
        e.set_caret(2, 0);
        rig.frame(&mut e, vec![]);
        assert_eq!(shown(&e), [0, 2, 3]);
        e
    };
    let mut rig = Rig::new();
    let mut e = start(&mut rig);
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);
    let mut e = start(&mut rig);
    e.paste("new\n");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "# A\na\nnew\n# B\nb");
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);
}

#[test]
fn ending_a_list_after_a_folded_item_leaves_it_folded() {
    let (mut rig, mut e) = open("- a\n  - b\n- ", 2, 2);
    click_arrow(&mut rig, &mut e, 0);
    e.key(Key::Enter, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "- a\n  - b\n");
    assert_eq!(shown(&e), [0, 2]);
}

/// A click (or a tap) at `at` in a pane without the keyboard, which the press gives it.
fn focusing_click(rig: &mut Rig, e: &mut Editor, at: Pos2, finger: bool) {
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: NONE };
    let touch = |phase| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos: at, force: None };
    let on = |phase, event| if finger { vec![touch(phase), Event::PointerMoved(at), event] } else { vec![Event::PointerMoved(at), event] };
    rig.frame(e, on(TouchPhase::Start, button(true)));
    rig.focused = true;
    rig.frame(e, vec![]);
    rig.frame(e, vec![]);
    let mut up = on(TouchPhase::End, button(false));
    if finger {
        up.push(Event::PointerGone);
    }
    rig.frame(e, up);
    rig.frame(e, vec![]);
}

#[test]
fn a_click_that_focuses_the_pane_folds_the_carets_heading() {
    for (width, col) in [(800.0, 4), (800.0, 0), (360.0, 4), (360.0, 0)] {
        for finger in [false, true] {
            let mut rig = Rig::new();
            (rig.width, rig.touch, rig.focused) = (width, finger, false);
            let mut e = Editor::new("# Title\nbody\nmore");
            e.set_caret(0, col);
            rig.frame(&mut e, vec![]);
            rig.frame(&mut e, vec![]);
            let at = on_screen(&e, lay(&e).fold_arrow(0).expect("an arrow").center());
            focusing_click(&mut rig, &mut e, at, finger);
            assert_eq!(shown(&e), [0], "{width} wide, caret at {col}, finger {finger}");
            assert_eq!(e.caret(), (0, col), "the caret stays");
            // The marker shows now, and the arrow is elsewhere: the same place still opens it.
            for _ in 0..30 {
                rig.frame(&mut e, vec![]);
            }
            focusing_click(&mut rig, &mut e, at, finger);
            assert_eq!(shown(&e), [0, 1, 2], "again: {width} wide, caret at {col}, finger {finger}");
        }
    }
}

#[test]
fn away_and_back_a_click_on_the_marker_places_the_caret() {
    let mut rig = Rig::new();
    rig.focused = false;
    let mut e = Editor::new("# Title\nbody");
    e.set_caret(0, 4);
    rig.frame(&mut e, vec![]);
    let at = on_screen(&e, lay(&e).fold_arrow(0).expect("an arrow").center());
    focusing_click(&mut rig, &mut e, at, false);
    assert_eq!(shown(&e), [0]);
    // (Later, so it is no double click.)
    for _ in 0..30 {
        rig.frame(&mut e, vec![Event::PointerMoved(at + Vec2::new(200.0, 100.0))]);
    }
    rig.click(&mut e, at);
    assert_eq!(shown(&e), [0], "it is the marker's place now");
    assert!(e.caret().1 < 2, "{:?}", e.caret());
}

#[test]
fn a_click_that_focuses_the_pane_ticks_the_carets_task() {
    for finger in [false, true] {
        let mut rig = Rig::new();
        (rig.touch, rig.focused) = (finger, false);
        let mut e = Editor::new("- [ ] task\nmore");
        e.set_caret(0, 3);
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        let at = on_screen(&e, lay(&e).lines[0].checkbox().expect("a box").center());
        focusing_click(&mut rig, &mut e, at, finger);
        assert_eq!(e.text(), "- [x] task\nmore", "finger {finger}");
        assert_eq!(e.caret(), (0, 3));
    }
}

#[test]
fn typed_lines_and_an_indented_one_stay_in_sight() {
    let (mut rig, mut e) = open("# A\na\n# B\nb", 2, 0);
    click_arrow(&mut rig, &mut e, 0);
    e.insert_text("new\n");
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "# A\na\nnew\n# B\nb");
    assert_eq!(shown(&e), [0, 1, 2, 3, 4]);

    let (mut rig, mut e) = open("- a\n  - b\n- c", 2, 3);
    click_arrow(&mut rig, &mut e, 0);
    (e.anchor, e.caret) = (Some(Pos::new(0, 2)), Pos::new(2, 3));
    e.key(Key::Tab, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "- a\n  - b\n  - c");
    assert_eq!(shown(&e), [0, 1, 2]);
}

#[test]
fn a_typed_heading_marker_shows_on_a_phone() {
    let (mut rig, mut e) = (Rig::new(), Editor::new("\npara"));
    (rig.width, rig.touch) = (360.0, true);
    rig.frame(&mut e, vec![]);
    for typed in ["#", "##", "###", "### "] {
        e.insert_text(&typed[typed.len() - 1..]);
        rig.frame(&mut e, vec![]);
        let texts = rig.frame(&mut e, vec![]);
        assert!(texts.iter().any(|t| t == typed), "{typed:?} in {texts:?}");
    }
    e.set_caret(1, 0);
    rig.frame(&mut e, vec![]);
    let texts = rig.frame(&mut e, vec![]);
    assert!(texts.iter().any(|t| t == "### "), "with the caret elsewhere too: {texts:?}");
}

#[test]
fn a_click_is_dropped_when_the_note_is_reloaded_under_it() {
    let press = |at, pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: NONE };
    let (mut rig, mut e) = open("top\n- [ ] one\n- [ ] two", 0, 0);
    let at = on_screen(&e, lay(&e).lines[2].checkbox().expect("a box").center());
    rig.frame(&mut e, vec![Event::PointerMoved(at), press(at, true)]);
    e.set_text("new\ntop\n- [ ] one\n- [ ] two");
    rig.frame(&mut e, vec![press(at, false)]);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.text(), "new\ntop\n- [ ] one\n- [ ] two");
    assert!(!e.take_changed());
    let at = on_screen(&e, lay(&e).lines[3].checkbox().expect("a box").center());
    rig.click(&mut e, at);
    assert_eq!(e.text(), "new\ntop\n- [ ] one\n- [x] two", "the next click ticks");

    let (mut rig, mut e) = open("x\n# A\na\n# B\nb", 0, 0);
    let at = on_screen(&e, lay(&e).fold_arrow(3).expect("an arrow").center());
    rig.frame(&mut e, vec![Event::PointerMoved(at), press(at, true)]);
    e.set_text("n\nm\nx\n# A\na\n# B\nb");
    rig.frame(&mut e, vec![press(at, false)]);
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e).len(), 7);
}

#[test]
fn an_edit_hides_nothing_that_was_in_sight() {
    let run = |text: &str, fold: usize, from: Option<(usize, usize)>, to: (usize, usize), key: Key, mods: Modifiers, after: &str| {
        let (mut rig, mut e) = open(text, text.lines().count() - 1, 0);
        click_arrow(&mut rig, &mut e, fold);
        assert!(shown(&e).len() < text.lines().count());
        e.set_caret(to.0, to.1);
        e.anchor = from.map(|(l, c)| Pos::new(l, c));
        rig.frame(&mut e, vec![]);
        assert_eq!(lay(&e).lines[fold].fold, Some(true), "still folded");
        e.key(key, mods);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.text(), after);
        assert_eq!(shown(&e).len(), after.lines().count(), "all of {after:?} is in sight");
    };
    run("- x\n  - p\n    - q\n  - r", 1, None, (1, 5), Key::Tab, Modifiers::SHIFT, "- x\n- p\n    - q\n  - r");
    run("## A\na\n## B\nb", 0, None, (0, 2), Key::Backspace, NONE, "# A\na\n## B\nb");
    run("# A\na\n# B\nb", 0, Some((0, 3)), (2, 3), Key::Delete, NONE, "# A\nb");
    run("# Notes\na\n# Notes\nb", 0, Some((0, 0)), (2, 0), Key::Delete, NONE, "# Notes\nb");
    // The same lines all through: only where the edit was tells which are left.
    run("# N\na\n# N\na", 0, Some((0, 0)), (2, 0), Key::Delete, NONE, "# N\na");
}

#[test]
fn a_click_where_the_dots_were_places_the_caret() {
    let (mut rig, mut e) = open(NOTE, 8, 6);
    click_arrow(&mut rig, &mut e, 0);
    let dots = on_screen(&e, lay(&e).fold_dots(0).expect("dots").center());
    rig.click(&mut e, dots);
    assert_eq!(shown(&e).len(), 9);
    for _ in 0..20 {
        rig.frame(&mut e, vec![]);
    }
    rig.click(&mut e, dots);
    assert_eq!(shown(&e).len(), 9);
    assert_eq!(e.caret(), (0, 5));
}

#[test]
fn a_click_on_the_start_of_a_headings_text_is_the_texts_at_any_zoom() {
    for zoom in [1.0, 1.5, 2.0, 3.0] {
        for width in [360.0, 800.0] {
            let mut rig = Rig::new();
            (rig.width, rig.zoom) = (width, zoom);
            let mut e = Editor::new("# Title\nbody\nend");
            e.set_caret(2, 0);
            rig.frame(&mut e, vec![]);
            rig.frame(&mut e, vec![]);
            let at = on_screen(&e, Pos2::new(lay(&e).lines[0].x + 1.0, lay(&e).lines[0].top + 10.0));
            rig.click(&mut e, at);
            assert_eq!(shown(&e), [0, 1, 2], "{width} wide, zoom {zoom}");
            assert_eq!(e.caret(), (0, 2));
        }
    }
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

/// A click, or a tap.
fn click_or_tap(rig: &mut Rig, e: &mut Editor, at: Pos2) {
    if rig.touch {
        rig.touch(e, TouchPhase::Start, at);
        rig.touch(e, TouchPhase::End, at);
        rig.frame(e, vec![]);
    } else {
        rig.click(e, at);
    }
}

#[test]
fn a_click_where_the_arrow_was_is_on_what_is_there_once_the_lines_moved() {
    let sections = "# One\na\n# Two\nb\n# Three\nc";
    let link = "see [l](http://example.com/a/long/address/that/wraps/in/a/narrow/pane) end\nmore text\n# A\na";
    // The note, its folded line, and how the layout changes.
    for (text, fold, change) in [(sections, 4, "zoom"), (sections, 4, "width"), (link, 2, "caret")] {
        for finger in [false, true] {
            let mut rig = Rig::new();
            (rig.width, rig.touch) = (if change == "caret" { 360.0 } else { 800.0 }, finger);
            let mut e = Editor::new(text);
            e.set_caret(1, 0);
            rig.frame(&mut e, vec![]);
            rig.frame(&mut e, vec![]);
            let at = on_screen(&e, lay(&e).fold_arrow(fold).expect("an arrow").center());
            click_or_tap(&mut rig, &mut e, at);
            let folded = shown(&e);
            assert!(folded.len() < text.lines().count());
            match change {
                "zoom" => rig.zoom = 2.0,
                "width" => rig.width = 700.0,
                _ => e.set_caret(0, 6),
            }
            for _ in 0..30 {
                rig.frame(&mut e, vec![]);
            }
            let under = lay(&e).at(at.x - lay(&e).left, at.y + e.scroll.pos).expect("a line").line;
            click_or_tap(&mut rig, &mut e, at);
            assert_eq!(shown(&e), folded, "{change}, finger {finger}");
            assert_eq!(e.caret().0, under, "{change}, finger {finger}");
        }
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

#[test]
fn a_double_click_on_dots_an_arrow_or_a_box_selects_nothing_and_asks_for_no_menu() {
    let twice = |rig: &mut Rig, e: &mut Editor, at: Pos2| {
        click_or_tap(rig, e, at);
        click_or_tap(rig, e, at);
    };
    for finger in [false, true] {
        // The dots: the second click is where the text is by then.
        let (mut rig, mut e) = open("# Project plan\nbody\nmore", 2, 0);
        rig.touch = finger;
        click_arrow(&mut rig, &mut e, 0);
        for _ in 0..30 {
            rig.frame(&mut e, vec![]);
        }
        let dots = on_screen(&e, lay(&e).fold_dots(0).expect("dots").center());
        twice(&mut rig, &mut e, dots);
        assert_eq!(shown(&e), [0, 1, 2]);
        assert_eq!((e.copy(), rig.menus), (None, 0), "finger {finger}");

        // An arrow and a box, with text selected elsewhere.
        let (mut rig, mut e) = open("# A\nbody\n- [ ] task\n# B\nend", 4, 0);
        rig.touch = finger;
        (e.anchor, e.caret) = (Some(Pos::new(4, 0)), Pos::new(4, 3));
        rig.frame(&mut e, vec![]);
        let arrow = on_screen(&e, lay(&e).fold_arrow(0).expect("an arrow").center());
        twice(&mut rig, &mut e, arrow);
        for _ in 0..30 {
            rig.frame(&mut e, vec![]);
        }
        let tick = on_screen(&e, lay(&e).lines[2].checkbox().expect("a box").center());
        twice(&mut rig, &mut e, tick);
        assert_eq!((e.copy().as_deref(), rig.menus), (Some("end"), 0), "finger {finger}");
    }
}

#[test]
fn a_fence_that_comes_and_goes_brings_back_only_the_fold_it_stopped() {
    let (mut rig, mut e) = open("- a\n  - b\n    - c\n      - d\nend", 4, 0);
    click_arrow(&mut rig, &mut e, 2);
    click_arrow(&mut rig, &mut e, 0);
    assert_eq!(shown(&e), [0, 4]);
    e.set_text("- a\n  - b\n```\n    - c\n      - d\nend");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 2, 3, 4, 5]);
    e.set_text("- a\n  - b\n    - c\n      - d\nend");
    rig.frame(&mut e, vec![]);
    assert_eq!(shown(&e), [0, 1, 2, 4], "c was in sight and stays, d is folded under it again");
}
