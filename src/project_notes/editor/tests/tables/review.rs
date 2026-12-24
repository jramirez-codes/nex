//! What a table must not do to what is around it: move the text being read, lose its shape to a
//! key, or hide a mark.

use egui::{Event, Key, Modifiers, PointerButton, Vec2};

use super::{LINKED, WIDE, cell, col, raw, rendered, spot, texts};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::{CTRL, NONE, Rig, laid_out, layout_of, typed};
use nex_host::notes::{FreshLine, line_hash};

/// `head`, a table of `rows` rows, and 60 lines after it; and the table's last line.
fn tall(rows: usize) -> (String, usize) {
    let mut note = vec!["top".to_owned(), String::new()];
    note.push("| description | availability | manufacturer | measurement | configuration |".to_owned());
    note.push("|---|---|---|---|---|".to_owned());
    note.extend((0..rows).map(|i| format!("| row{i} | yes | workshop | metres | plain |")));
    let last = note.len() - 1;
    note.push(String::new());
    note.extend((0..60).map(|i| format!("after {i}")));
    (note.join("\n"), last)
}

/// Where the text of `line` starts on screen.
fn y_of(e: &Editor, line: usize) -> f32 {
    layout_of(e).caret_rect(line, 0).min.y - e.scroll.pos
}

fn frames(rig: &mut Rig, e: &mut Editor) {
    rig.frame(e, vec![]);
    rig.frame(e, vec![]);
}

#[test]
fn a_new_row_after_enter_moves_nothing() {
    for width in [360.0, 800.0] {
        let mut rig = Rig::new();
        rig.width = width;
        let (text, last) = tall(12);
        let (mut e, _) = laid_out(&mut rig, &text, last);
        e.set_caret(last, e.lines[last].chars().count());
        frames(&mut rig, &mut e);
        e.scroll.set((layout_of(&e).lines[last].top - 300.0).max(0.0));
        frames(&mut rig, &mut e);
        let was = y_of(&e, last);
        e.key(Key::Enter, NONE);
        frames(&mut rig, &mut e);
        assert_eq!(e.caret(), (last + 1, 0));
        assert!(raw(&e, last), "still open under it");
        assert!((y_of(&e, last) - was).abs() <= 1.0, "Enter: {was} to {}", y_of(&e, last));
        typed(&mut e, "|");
        frames(&mut rig, &mut e);
        assert!(raw(&e, last) && raw(&e, last + 1), "a row now");
        assert!((y_of(&e, last) - was).abs() <= 1.0, "a row: {was} to {}", y_of(&e, last));
    }
}

#[test]
fn a_second_enter_leaves_the_table_and_the_caret_where_it_is() {
    let mut rig = Rig::new();
    rig.width = 360.0;
    let (text, last) = tall(12);
    let (mut e, _) = laid_out(&mut rig, &text, last);
    e.set_caret(last, e.lines[last].chars().count());
    frames(&mut rig, &mut e);
    e.scroll.set((layout_of(&e).lines[last].top - 300.0).max(0.0));
    e.key(Key::Enter, NONE);
    frames(&mut rig, &mut e);
    let was = y_of(&e, last + 1);
    e.key(Key::Enter, NONE);
    frames(&mut rig, &mut e);
    assert!(rendered(&e, last), "closed");
    assert!((y_of(&e, last + 1) - was).abs() <= 1.0, "{was} to {}", y_of(&e, last + 1));
}

#[test]
fn only_enter_keeps_a_table_open_from_the_line_under_it() {
    let mut rig = Rig::new();
    let (text, last) = tall(3);
    let (mut e, _) = laid_out(&mut rig, &text, last + 1);
    assert!(rendered(&e, last), "the caret was put under it");
    e.set_caret(last, e.lines[last].chars().count());
    e.key(Key::Enter, NONE);
    frames(&mut rig, &mut e);
    assert!(raw(&e, last));
    e.set_caret(0, 0);
    frames(&mut rig, &mut e);
    assert!(rendered(&e, last), "the caret has left");
    e.set_caret(last + 1, 0);
    frames(&mut rig, &mut e);
    assert!(rendered(&e, last), "and come back");
}

#[test]
fn text_being_read_stays_when_a_table_above_the_view_closes_and_opens() {
    for width in [360.0, 800.0] {
        let mut rig = Rig::new();
        rig.width = width;
        let (text, last) = tall(20);
        let (mut e, _) = laid_out(&mut rig, &text, last);
        let read = last + 25;
        e.scroll.set(layout_of(&e).lines[read].top - 100.0);
        frames(&mut rig, &mut e);
        let was = y_of(&e, read);
        for focused in [false, true] {
            rig.focused = focused;
            frames(&mut rig, &mut e);
            assert_eq!(raw(&e, last), focused);
            assert!((y_of(&e, read) - was).abs() <= 1.0, "focused {focused}: {was} to {}", y_of(&e, read));
        }
    }
}

/// `text` with `from..to` selected after `key`; undone it is as before.
fn formatted(text: &str, from: (usize, usize), to: (usize, usize), key: Key) -> Editor {
    let mut e = Editor::new(text);
    e.set_caret(from.0, from.1);
    e.move_to(Pos::new(to.0, to.1), true);
    e.key(key, CTRL);
    let after = e.text();
    if after != text {
        e.undo();
        assert_eq!(e.text(), text, "undone");
        e.redo();
        assert_eq!(e.text(), after, "redone");
    }
    e
}

#[test]
fn formatting_over_a_table_goes_cell_by_cell() {
    const T: &str = "| a | b |\n|---|---|\n| c | d |";
    const BOLD: &str = "| **a** | **b** |\n|---|---|\n| **c** | **d** |";
    let e = formatted(T, (0, 0), (2, 9), Key::B);
    assert_eq!(e.text(), BOLD);
    assert_eq!(e.selection(), Some((Pos::new(0, 0), Pos::new(2, 17))));
    assert_eq!(formatted(BOLD, (0, 0), (2, 17), Key::B).text(), T, "and off again");
    assert_eq!(formatted(T, (0, 0), (2, 9), Key::I).text(), "| *a* | *b* |\n|---|---|\n| *c* | *d* |");
    // Across the cells of one row, from inside the first to inside the last.
    let e = formatted("| one | two | six |\n|---|---|---|", (0, 3), (0, 16), Key::B);
    assert_eq!(e.text(), "| o**ne** | **two** | **si**x |\n|---|---|---|");
    let (a, b) = e.selection().expect("still selected");
    let chars: Vec<char> = e.lines[0].chars().collect();
    assert_eq!(chars[a.col..b.col].iter().collect::<String>(), "ne** | **two** | **si");
    // A cell that would be another kind of line by itself, an escaped pipe, and an empty cell.
    let e = formatted("| # x | a\\|b | |\n|---|---|---|", (0, 0), (0, 16), Key::B);
    assert_eq!(e.text(), "| **# x** | **a\\|b** | |\n|---|---|---|");
}

#[test]
fn formatting_at_the_caret_stays_in_its_cell_and_off_the_dashes() {
    const T: &str = "| one | two |\n|---|---|";
    let at = |line: usize, col: usize, key: Key| {
        let mut e = Editor::new(T);
        e.set_caret(line, col);
        e.key(key, CTRL);
        e.text()
    };
    assert_eq!(at(0, 3, Key::B), "| **one** | two |\n|---|---|");
    assert_eq!(at(0, 9, Key::I), "| one | *two* |\n|---|---|");
    for key in [Key::B, Key::I, Key::K] {
        assert_eq!(at(1, 2, key), T);
    }
    assert_eq!(formatted(T, (0, 2), (0, 11), Key::K).text(), T, "no link over two cells");
    assert_eq!(formatted(T, (0, 2), (0, 5), Key::K).text(), "| [one]() | two |\n|---|---|");
}

#[test]
fn the_word_read_in_a_cell_is_in_a_colour_that_reads_on_its_mark() {
    let mut rig = Rig::new();
    let mut e = Editor::new(LINKED);
    e.set_caret(2, 0);
    e.move_to(Pos::new(2, e.lines[2].chars().count()), true);
    frames(&mut rig, &mut e);
    assert!(e.start_reading());
    frames(&mut rig, &mut e);
    assert!(rendered(&e, 2));
    let at = spot(&e, 2, 0, 1);
    assert!(rig.filled.iter().any(|(r, c)| r.contains(at) && *c == rig.theme.accent), "marked");
    let over: Vec<_> = rig.tinted.iter().filter(|(_, clip)| clip.contains(at)).collect();
    assert!(!over.is_empty(), "the word is painted over its mark");
    assert!(over.iter().all(|(c, _)| *c != rig.theme.accent));
}

/// [`WIDE`] with a link in its header, shown row by row.
fn headed(rig: &mut Rig) -> Editor {
    rig.width = 360.0;
    let text = WIDE.replacen("description", "[description](https://a.example/h)", 1);
    let (e, _) = laid_out(rig, &text, 0);
    assert_eq!(texts(&e, 2)[0], "description");
    assert!(cell(&e, 2, 0).at.y >= layout_of(&e).lines[2].height, "row by row");
    e
}

#[test]
fn a_header_shown_among_the_first_rows_cells_takes_clicks() {
    let mut rig = Rig::new();
    let mut e = headed(&mut rig);
    let at = spot(&e, 2, 0, 2);
    rig.modifiers = CTRL;
    let click = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: CTRL };
    for events in [vec![Event::PointerMoved(at)], vec![click(true)], vec![click(false)], vec![]] {
        rig.frame(&mut e, events);
    }
    assert_eq!(rig.opened, ["https://a.example/h"]);
    rig.modifiers = Modifiers::NONE;
    rig.time += 1.0;
    let (at, want) = (spot(&e, 2, 1, 3), col(&e, 2, 1, 3));
    rig.click(&mut e, at);
    assert_eq!(e.caret(), (2, want));
}

#[test]
fn a_change_to_such_a_header_is_highlighted_over_its_cells() {
    let mut rig = Rig::new();
    let mut e = headed(&mut rig);
    let hash = line_hash(&e.lines[2]);
    e.set_fresh(&[FreshLine { line: 2, hash, id: 1 }]);
    frames(&mut rig, &mut e);
    for c in 0..5 {
        let at = spot(&e, 2, c, 0);
        let width = layout_of(&e).width;
        assert!(rig.filled.iter().any(|(r, _)| r.contains(at) && (r.width() - width).abs() < 0.1), "cell {c}");
    }
}

#[test]
fn a_match_in_such_a_header_shows_with_the_headers_line_out_of_view() {
    let mut rig = Rig::new();
    let mut e = headed(&mut rig);
    let text = format!("measurement\n{}\n{}", e.text(), "line\n".repeat(60));
    e = laid_out(&mut rig, &text, 0).0;
    e.open_find();
    assert!(e.find_type("measurement"));
    frames(&mut rig, &mut e);
    let lay = layout_of(&e);
    e.scroll.set(lay.lines[3].top + lay.lines[3].height + 20.0);
    frames(&mut rig, &mut e);
    let at = spot(&e, 3, 3, 1);
    assert!(at.y > 0.0);
    assert!(rig.rects.iter().any(|r| r.contains(at) && r.width() < 200.0), "{at:?}");
}

#[test]
fn an_escaped_pipe_in_an_address_opens_as_a_pipe() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "| a |\n|---|\n| [x](https://a.example/?q=a\\|b) |\n\nfar", 4);
    let at = spot(&e, 2, 0, 0);
    let at = Vec2::new(at.x - layout_of(&e).left, at.y + e.scroll.pos);
    assert_eq!(e.link_under(at).as_deref(), Some("https://a.example/?q=a|b"));
}

#[test]
fn up_into_a_wrapped_cell_lands_on_its_last_row() {
    let long = "words that go on and on ".repeat(8);
    let mut rig = Rig::new();
    rig.width = 400.0;
    let (e, _) = laid_out(&mut rig, &format!("| a | b |\n|---|---|\n| {long}| x |\nunder"), 3);
    let c = cell(&e, 2, 0);
    assert!(c.galley.rows.len() > 1);
    let lay = layout_of(&e);
    let row = |to: Pos| c.galley.layout_from_cursor(egui::text::CCursor { index: to.col - 2, prefer_next_row: true }).row;
    assert_eq!(row(lay.vertical(Pos::new(3, 0), -1, 12.0).expect("a line above")), c.galley.rows.len() - 1);
    assert_eq!(row(lay.vertical(Pos::new(1, 0), 1, 12.0).expect("a line below")), 0);
}
