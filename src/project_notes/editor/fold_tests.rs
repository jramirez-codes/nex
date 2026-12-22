//! Folding in the whole editor: the arrows, what they hide, and the caret and edits around it.

use egui::{Event, Key, Modifiers, Pos2, Vec2};

use crate::project_notes::editor::Editor;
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
