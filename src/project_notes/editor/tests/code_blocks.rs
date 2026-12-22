//! Fenced code blocks: open and closed, their colours, and the caret and selections in them.

use egui::{Key, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::{NONE, Rig, laid_out, layout_of, places};
use crate::project_notes::editor::view::Hit;

#[test]
fn a_code_block_is_raw_as_a_whole() {
    let mut rig = Rig::new();
    let mut e = Editor::new("```\nlet x = 1;\n```\nafter");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().filter(|t| t.as_str() == "```").count() == 2, "{shown:?}");
    e.set_caret(3, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(!shown.iter().any(|t| t.contains("```")), "{shown:?}");
    assert!(shown.iter().any(|t| t == "let x = 1;"));
}

#[test]
fn code_fences_are_raw_with_the_caret_inside() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "```\nx\n```\nafter", 3);
    assert!(!shown.iter().any(|t| t.contains("```")), "{shown:?}");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert_eq!(shown.iter().filter(|t| t.as_str() == "```").count(), 2, "{shown:?}");
}

#[test]
fn a_code_blocks_lines_stay_when_it_opens() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "a\n```rust\nlet x = 1;\n```\nb", 0);
    assert!(!shown.iter().any(|t| t.contains("```")), "{shown:?}");
    let closed = places(&e);
    let lay = layout_of(&e);
    assert!(lay.lines[1].galley.is_none() && lay.lines[3].galley.is_none());
    assert!((lay.lines[1].height - lay.lines[1].pitch).abs() < 1e-3 && !lay.lines[1].hidden);
    e.set_caret(2, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "```rust"), "{shown:?}");
    assert_eq!(places(&e), closed);
}

const CODE_NOTE: &str = "```\nlet x = 1;\n```\nafter the block, a longer line";

fn rendered_code(rig: &mut Rig) -> Editor {
    let mut e = Editor::new(CODE_NOTE);
    e.set_caret(3, 0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    e
}

/// Frames of `e` until its code colours are in and laid out.
fn colored(rig: &mut Rig, e: &mut Editor) {
    rig.frame(e, vec![]);
    while e.highlights.busy() {
        std::thread::yield_now();
        rig.frame(e, vec![]);
    }
}

/// The colours the text of line `line` is drawn in.
fn drawn(e: &Editor, line: usize) -> Vec<egui::Color32> {
    layout_of(e).lines[line].galley.as_ref().expect("drawn").job.sections.iter().map(|s| s.format.color).collect()
}

#[test]
fn a_code_blocks_layout_does_not_wait_for_its_colours() {
    let mut rig = Rig::new();
    let mut e = Editor::new("```ts\nconst a: number = 1;\n```");
    let gate = e.highlights.gate.clone();
    let held = gate.lock().unwrap();
    rig.frame(&mut e, vec![]);
    assert_eq!(drawn(&e, 1).len(), 1, "plain until the colours are ready");
    drop(held);
    colored(&mut rig, &mut e);
    assert!(drawn(&e, 1).len() > 1, "then laid out again: {:?}", drawn(&e, 1));
}

/// The colour each char of line `line` is drawn in.
fn drawn_chars(e: &Editor, line: usize) -> Vec<egui::Color32> {
    let job = &layout_of(e).lines[line].galley.as_ref().expect("drawn").job;
    job.sections.iter().flat_map(|s| job.text[s.byte_range.clone()].chars().map(|_| s.format.color)).collect()
}

#[test]
fn a_keystrokes_own_frame_keeps_the_lines_colours() {
    let line = "let é = \"a😀b\"; // c";
    // A block of one line and one of more, typed in before, inside and after multi-byte chars.
    for text in [format!("```rust\n{line}\n```"), format!("```rust\n{line}\nlet z = 1;\n```")] {
        for (col, typed) in [(4, "x"), (5, "x"), (10, "é"), (11, "😀"), (line.chars().count(), "d")] {
            let mut rig = Rig::new();
            let mut e = Editor::new(&text);
            e.set_caret(1, col);
            colored(&mut rig, &mut e);
            let mut want = drawn_chars(&e, 1);
            assert!(want.windows(2).any(|w| w[0] != w[1]), "coloured");

            let gate = e.highlights.gate.clone();
            let _held = gate.lock().unwrap();
            e.insert_text(typed);
            rig.frame(&mut e, vec![]);
            let got = drawn_chars(&e, 1);
            // The typed char's own colour is the worker's to say.
            want.insert(col, got[col]);
            assert_eq!(got, want, "{typed} at {col} in {text:?}");
        }
    }
}

#[test]
fn a_keystroke_in_a_long_code_block_highlights_a_bounded_number_of_lines() {
    use std::sync::atomic::Ordering;
    let mut rig = Rig::new();
    let mut e = Editor::new(&format!("```rust\n{}```", "let a = 1;\n".repeat(3000)));
    e.set_caret(1500, 0);
    colored(&mut rig, &mut e);
    let read = e.highlights.highlighted.clone();
    assert_eq!(read.load(Ordering::Relaxed), 3000);

    e.insert_text("x");
    colored(&mut rig, &mut e);
    assert_eq!(read.load(Ordering::Relaxed), 3001, "only the edited line");

    // An opening comment recolours all that follows.
    e.insert_text("/*");
    colored(&mut rig, &mut e);
    assert_eq!(drawn(&e, 3000).len(), 1, "the last line is all comment: {:?}", drawn(&e, 3000));
}

#[test]
fn a_click_in_a_rendered_code_line_lands_on_the_char() {
    let mut rig = Rig::new();
    let e = rendered_code(&mut rig);
    let lay = layout_of(&e);
    assert!(lay.lines[0].galley.is_none() && !lay.lines[1].raw, "the block is rendered");
    let (x, y) = (lay.caret_rect(1, 3).min.x + 0.5, lay.lines[1].top + 2.0);
    assert_eq!(lay.col_at(1, Vec2::new(x, y)), 3);
    assert_eq!(lay.hit(Vec2::new(x, y)), Some(Hit::Text(Pos::new(1, 3))));
    let past = lay.hit(Vec2::new(600.0, y));
    assert_eq!(past, Some(Hit::Text(Pos::new(1, 10))), "past the end is the end");
    let on_fence = lay.hit(Vec2::new(x, lay.lines[0].top + 2.0));
    assert_eq!(on_fence, Some(Hit::Text(Pos::new(0, 0))), "a blank fence row is its own line");
}

#[test]
fn up_and_down_keep_their_x_through_a_code_block() {
    let mut rig = Rig::new();
    let mut e = rendered_code(&mut rig);
    e.set_caret(3, 6);
    rig.frame(&mut e, vec![]);
    let x = layout_of(&e).caret_rect(3, 6).min.x;
    e.key(Key::ArrowUp, NONE);
    assert_eq!(e.caret().0, 2, "onto the closing fence");
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowUp, NONE);
    let (line, col) = e.caret();
    assert_eq!(line, 1);
    let at = layout_of(&e).caret_rect(1, col).min.x;
    assert!((at - x).abs() < 8.0, "x {x} became {at}");
    assert!(col > 0);
    rig.focused = false;
    rig.frame(&mut e, vec![]);
    rig.focused = true;
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret().0, 2);
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowDown, NONE);
    let (line, col) = e.caret();
    assert_eq!(line, 3);
    let back = layout_of(&e).caret_rect(3, col).min.x;
    assert!((back - x).abs() < 8.0, "x {x} came back as {back}");
}

#[test]
fn a_selection_in_a_rendered_code_block_is_highlighted() {
    let mut rig = Rig::new();
    rig.focused = false;
    let mut e = rendered_code(&mut rig);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let rects = lay.selection_rects(Pos::new(1, 2), Pos::new(1, 6));
    assert_eq!(rects.len(), 1);
    let want = lay.caret_rect(1, 6).min.x - lay.caret_rect(1, 2).min.x;
    assert!((rects[0].width() - want).abs() < 0.5 && want > 10.0, "{} vs {want}", rects[0].width());
    assert!(!lay.selection_rects(Pos::new(1, 5), Pos::new(3, 2)).is_empty());
}

#[test]
fn a_new_palette_recolours_the_code() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "```rust\nlet a = 1;\n```\nafter", 3);
    colored(&mut rig, &mut e);
    let colors = |e: &Editor| {
        let galley = layout_of(e).lines[1].galley.clone().expect("code");
        galley.job.sections.iter().map(|s| s.format.color).collect::<Vec<_>>()
    };
    let new = egui::Color32::from_rgb(1, 2, 3);
    assert!(!colors(&e).contains(&new));
    rig.theme.magenta = new;
    colored(&mut rig, &mut e);
    assert!(colors(&e).contains(&new), "the keyword takes the new colour: {:?}", colors(&e));
}
