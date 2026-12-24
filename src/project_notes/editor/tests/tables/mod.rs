//! Tables through the whole editor: rendered or raw, the grid and row by row, the pointer on
//! their cells, and what moves when they open and close. `random` holds what is true of any table.

use std::sync::Arc;

use egui::{Event, Galley, PointerButton, Pos2, Rect, TouchPhase, Vec2};

use super::{CTRL, NONE, Rig, laid_out, layout_of};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{Pos, table};

mod random;
mod review;

/// Lines 2 to 5 are the table.
const NOTE: &str = "intro pear\n\n| name | qty |\n|------|-----|\n| apple | 3 |\n| pear | 12 |\n\nafter";

/// Too many long words to stand side by side in a narrow pane.
const WIDE: &str = "intro\n\n| description | availability | manufacturer | measurement | configuration |\n|---|---|---|---|---|\n\
    | wonderful | everywhere | independent | centimetres | professional |\n| second |  | workshop | supercalifragilisticexpialidociousness | plain |\n\nafter";

fn rendered(e: &Editor, line: usize) -> bool {
    let v = &layout_of(e).lines[line];
    v.table.is_some() && v.galley.is_none() && !v.raw
}

fn raw(e: &Editor, line: usize) -> bool {
    let v = &layout_of(e).lines[line];
    v.table.is_none() && v.galley.is_some() && v.raw
}

/// A laid-out cell: where its text is from its line's top left, and the text.
struct Spot {
    at: Vec2,
    galley: Arc<Galley>,
}

fn cell(e: &Editor, line: usize, c: usize) -> Spot {
    let cell = &layout_of(e).lines[line].table.as_ref().expect("a rendered table line").cells[c];
    Spot { at: cell.at, galley: cell.galley.clone() }
}

/// Where each shown char of `galley`, at `at` in its line, is from the line's top left.
fn chars(at: Vec2, galley: &Galley) -> Vec<(char, Rect)> {
    let mut out = Vec::new();
    for row in &galley.rows {
        for g in &row.glyphs {
            let x = at.x + row.pos.x + g.pos.x;
            let (top, bottom) = (at.y + row.min_y(), at.y + row.max_y());
            out.push((g.chr, Rect::from_min_max(Pos2::new(x, top), Pos2::new(x + g.advance_width, bottom))));
        }
    }
    out
}

/// [`chars`] of cell `c` of `line`.
fn chars_of(e: &Editor, line: usize, c: usize) -> Vec<(char, Rect)> {
    let cell = cell(e, line, c);
    chars(cell.at, &cell.galley)
}

/// On screen, the left half of shown char `i` of cell `c` of `line`.
fn spot(e: &Editor, line: usize, c: usize, i: usize) -> Pos2 {
    let lay = layout_of(e);
    let v = &lay.lines[line];
    let r = chars_of(e, line, c)[i].1;
    Pos2::new(lay.left + v.x + r.left() + r.width() * 0.25, v.top + r.center().y - e.scroll.pos)
}

/// The column in its line of source char `i` of cell `c`.
fn col(e: &Editor, line: usize, c: usize, i: usize) -> usize {
    table::cells(&e.lines[line])[c].start + i
}

fn press(rig: &mut Rig, e: &mut Editor, at: Pos2, pressed: bool) {
    rig.frame(e, vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: NONE }]);
}

fn texts(e: &Editor, line: usize) -> Vec<String> {
    let cells = &layout_of(e).lines[line].table.as_ref().expect("a rendered table line").cells;
    cells.iter().map(|c| c.galley.text().to_owned()).collect()
}

#[test]
fn a_table_is_rendered_until_the_caret_is_in_it() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, NOTE, 0);
    assert!((2..6).all(|l| rendered(&e, l)));
    assert!(!shown.iter().any(|t| t.contains('|') || t.contains("---")), "{shown:?}");
    for line in 2..6 {
        e.set_caret(line, 1);
        let shown = rig.frame(&mut e, vec![]);
        assert!((2..6).all(|l| raw(&e, l)), "caret in line {line}");
        assert!(shown.iter().any(|t| t == "| apple | 3 |"), "{shown:?}");
    }
    rig.focused = false;
    let shown = rig.frame(&mut e, vec![]);
    assert!((2..6).all(|l| rendered(&e, l)));
    assert!(!shown.iter().any(|t| t.contains('|')), "{shown:?}");
}

#[test]
fn columns_are_aligned_and_clicks_still_land() {
    const ALIGNED: &str = "top\n\n| k | centred heading | right heading |\n|---|:-:|--:|\n| x | ab | cd |";
    let extent = |e: &Editor, line: usize, c: usize| {
        let all = chars_of(e, line, c);
        (all[0].1.left(), all.last().expect("chars").1.right())
    };
    for c in 1..3 {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, ALIGNED, 0);
        let (head, short) = (extent(&e, 2, c), extent(&e, 4, c));
        assert!(short.1 - short.0 < (head.1 - head.0) / 2.0);
        if c == 1 {
            assert!(((head.0 + head.1) - (short.0 + short.1)).abs() < 2.0, "{head:?} {short:?}");
        } else {
            assert!((head.1 - short.1).abs() < 1.0, "{head:?} {short:?}");
        }
        let at = spot(&e, 4, c, 1);
        let want = col(&e, 4, c, 1);
        rig.click(&mut e, at);
        assert_eq!(e.caret(), (4, want));
    }
}

#[test]
fn a_click_in_a_grid_cell_opens_the_table_on_release() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, NOTE, 0);
    let (at, want) = (spot(&e, 5, 0, 2), col(&e, 5, 0, 2));
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    press(&mut rig, &mut e, at, true);
    assert!(rendered(&e, 5), "not while the press is held");
    press(&mut rig, &mut e, at, false);
    assert!(raw(&e, 5));
    assert_eq!(e.caret(), (5, want));

    // And it doesn't close under a press outside it before the release.
    rig.time += 1.0;
    let lay = layout_of(&e);
    let below = Pos2::new(lay.left + 2.0, lay.lines[7].top + lay.lines[7].height / 2.0 - e.scroll.pos);
    rig.frame(&mut e, vec![Event::PointerMoved(below)]);
    press(&mut rig, &mut e, below, true);
    assert!(raw(&e, 5), "not while the press is held");
    press(&mut rig, &mut e, below, false);
    assert!(rendered(&e, 5));
    assert_eq!(e.caret().0, 7);
}

#[test]
fn a_click_in_a_cell_of_a_row_by_row_table_lands_on_the_char() {
    let mut rig = Rig::new();
    rig.width = 360.0;
    let (mut e, _) = laid_out(&mut rig, WIDE, 0);
    assert!(cell(&e, 4, 1).at.y > cell(&e, 4, 0).at.y && cell(&e, 4, 1).at.x == 0.0, "row by row");
    let labels = |l: usize| layout_of(&e).lines[l].table.as_ref().map(|t| t.labels.len());
    assert!(layout_of(&e).lines[2].height < 4.0 && labels(4) == Some(0));
    assert!(labels(5) > Some(0));
    let (at, want) = (spot(&e, 4, 2, 3), col(&e, 4, 2, 3));
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    press(&mut rig, &mut e, at, true);
    assert!(rendered(&e, 4), "not while the press is held");
    press(&mut rig, &mut e, at, false);
    assert!(raw(&e, 4));
    assert_eq!(e.caret(), (4, want));
}

#[test]
fn a_selection_covers_the_text_of_a_rendered_cell() {
    for (note, width, line) in [(NOTE, 800.0, 5), (WIDE, 360.0, 4)] {
        let mut rig = Rig::new();
        rig.width = width;
        rig.focused = false;
        let (e, _) = laid_out(&mut rig, note, 0);
        assert!(rendered(&e, line));
        let cols = table::cells(&e.lines[line])[0].clone();
        let lay = layout_of(&e);
        let rects = lay.selection_rects(Pos::new(line, cols.start), Pos::new(line, cols.end));
        let v = &lay.lines[line];
        for (ch, r) in chars_of(&e, line, 0) {
            let c = r.center() + Vec2::new(v.x, v.top);
            assert!(rects.iter().any(|s| s.contains(c)), "{ch:?} at {c:?} in {rects:?}");
        }
    }
}

#[test]
fn the_caret_of_a_rendered_aligned_cell_is_at_its_text() {
    for dashes in [":-:", "--:"] {
        let note = format!("top\n\n| a wide heading |\n|{dashes}|\n| x |");
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, &note, 0);
        // A press moves the caret into the cell while the table stays rendered, so the caret is
        // painted from this.
        let at = spot(&e, 4, 0, 0);
        rig.frame(&mut e, vec![Event::PointerMoved(at)]);
        press(&mut rig, &mut e, at, true);
        assert!(rendered(&e, 4));
        let (lay, (line, at_col)) = (layout_of(&e), e.caret());
        let want = lay.lines[line].x + chars_of(&e, 4, 0)[0].1.left();
        let got = lay.caret_rect(line, at_col).min.x;
        assert!((got - want).abs() <= 1.0, "{dashes}: the caret is at {got}, its char at {want}");
    }
}

#[test]
fn a_click_on_the_cell_after_an_empty_one_is_that_cells() {
    // Row by row, with more cells than the header: nothing is between the empty cell and the next.
    const EXTRA: &str = "top\n\n| description | availability |\n|---|---|\n| x | y |  | z |";
    // And with a label between them.
    const UNDER: &str = "top\n\n| description | availability |\n|---|---|\n| x | y |\n|  | value |";
    for (note, line, c) in [(EXTRA, 4, 3), (UNDER, 5, 1)] {
        let mut rig = Rig::new();
        rig.width = 200.0;
        let (mut e, _) = laid_out(&mut rig, note, 0);
        assert!(cell(&e, line, 1).at.y > cell(&e, line, 0).at.y, "row by row");
        let want = col(&e, line, c, 0);
        // Near the top of the text.
        let lay = layout_of(&e);
        let r = chars_of(&e, line, c)[0].1;
        let at = Pos2::new(lay.left + lay.lines[line].x + r.left() + 1.0, lay.lines[line].top + r.top() + 1.0 - e.scroll.pos);
        rig.click(&mut e, at);
        assert_eq!(e.caret(), (line, want), "{note:?}");
    }
}

const LINKED: &str = "| a | b |\n|---|---|\n| [text](https://a.example/b) | x |\n\nfar";

#[test]
fn a_link_in_a_cell_opens_by_ctrl_click_and_by_tap() {
    for touch in [false, true] {
        let mut rig = Rig::new();
        (rig.touch, rig.ctrl) = (touch, touch);
        let (mut e, _) = laid_out(&mut rig, LINKED, 4);
        assert_eq!(texts(&e, 2), ["text", "x"]);
        let at = spot(&e, 2, 0, 1);
        if touch {
            rig.time += 1.0;
            rig.touch(&mut e, TouchPhase::Start, at);
            rig.touch(&mut e, TouchPhase::End, at);
            rig.frame(&mut e, vec![]);
        } else {
            rig.modifiers = CTRL;
            let click = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: CTRL };
            for events in [vec![Event::PointerMoved(at)], vec![click(true)], vec![click(false)], vec![]] {
                rig.frame(&mut e, events);
            }
        }
        assert_eq!(rig.opened, ["https://a.example/b"], "touch {touch}");
        assert_eq!(e.caret(), (4, 0));
        assert!(rendered(&e, 2));
    }
}

/// The boxes of the text of every row of every cell and label of the table lines `lines`, in
/// column coordinates.
fn boxes(e: &Editor, lines: std::ops::Range<usize>) -> Vec<(String, Rect)> {
    let mut out = Vec::new();
    for v in &layout_of(e).lines[lines] {
        let line = v.table.as_ref().expect("a rendered table line");
        let cells = line.cells.iter().map(|c| (c.at, &c.galley));
        for (at, g) in cells.chain(line.labels.iter().map(|(at, g)| (*at, g))) {
            for row in &g.rows {
                let mut seen = row.glyphs.iter().filter(|c| !c.chr.is_whitespace()).map(|c| (c.pos.x, c.pos.x + c.advance_width));
                let Some(first) = seen.next() else { continue };
                let (a, b) = seen.fold(first, |(a, b), (l, r)| (a.min(l), b.max(r)));
                let off = Vec2::new(v.x + at.x + row.pos.x, v.top + at.y);
                let r = Rect::from_min_max(Pos2::new(a, row.min_y()), Pos2::new(b, row.max_y()));
                out.push((g.text().to_owned(), r.translate(off)));
            }
        }
    }
    out
}

#[test]
fn a_wide_table_on_a_phone_cuts_nothing_off() {
    let mut rig = Rig::new();
    rig.width = 360.0;
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, WIDE, 0);
    rig.frame(&mut e, vec![]);
    let all = boxes(&e, 2..6);
    let width = layout_of(&e).width;
    for (i, (text, r)) in all.iter().enumerate() {
        assert!(r.left() >= -0.5 && r.right() <= width + 0.5, "{text:?} {r:?} in {width}");
        for (other, o) in &all[i + 1..] {
            assert!(!r.shrink(0.5).intersects(o.shrink(0.5)), "{text:?} {r:?} over {other:?} {o:?}");
        }
    }
    let painted: Vec<&str> = rig.painted.iter().map(|(_, g)| g.text()).collect();
    for word in WIDE.lines().skip(2).take(4).flat_map(str::split_whitespace).filter(|w| w.chars().any(char::is_alphanumeric)) {
        assert!(painted.iter().any(|t| t.contains(word)), "{word:?} not in {painted:?}");
    }
}

#[test]
fn a_long_cell_wraps_and_the_row_is_as_high_as_it() {
    let long = "lorem ipsum dolor sit amet ".repeat(12);
    let note = format!("top\n\n| key | text |\n|---|---|\n| a | {long}|");
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, &note, 0);
    let (short, tall) = (cell(&e, 4, 0).galley.size().y, cell(&e, 4, 1).galley.size().y);
    assert!(cell(&e, 4, 1).galley.rows.len() > 1 && tall > short * 1.5);
    // Its padding above and below.
    assert!((layout_of(&e).lines[4].height - tall - 8.0).abs() < 0.5, "{} for {tall}", layout_of(&e).lines[4].height);
}

#[test]
fn rows_of_other_lengths_show_all_their_cells() {
    const UNEVEN: &str = "top\n\n| a | b | c |\n|---|---|---|\n| only |\n| 1 | 2 | 3 | 4 | 5 |\n| x |  | z |";
    for width in [800.0, 200.0] {
        let mut rig = Rig::new();
        rig.width = width;
        let (e, _) = laid_out(&mut rig, UNEVEN, 0);
        assert_eq!(texts(&e, 4), ["only"]);
        assert_eq!(texts(&e, 5), ["1", "2", "3", "4", "5"]);
        assert_eq!(texts(&e, 6), ["x", "", "z"]);
    }
}

#[test]
fn a_table_of_a_header_alone_shows_it_wide_and_narrow() {
    const HEAD: &str = "top\n\n| alphabetical | beta |\n|---|---|\n\nafter";
    for width in [800.0, 150.0] {
        let mut rig = Rig::new();
        rig.width = width;
        let (e, shown) = laid_out(&mut rig, HEAD, 0);
        assert_eq!(texts(&e, 2), ["alphabetical", "beta"]);
        assert!(shown.iter().any(|t| t == "alphabetical") && shown.iter().any(|t| t == "beta"), "{shown:?}");
        let lay = layout_of(&e);
        let below = |c: Spot| c.at.y + c.galley.size().y;
        assert!((0..2).all(|c| below(cell(&e, 2, c)) <= lay.lines[2].height + 0.5), "inside its own line at {width}");
        assert!(lay.lines[4].top >= lay.lines[3].top + lay.lines[3].height);
    }
}

#[test]
fn an_escaped_pipe_shows_as_a_pipe() {
    const PIPES: &str = "top\n\n| a \\| b | c |\n|---|---|\n| x\\|y | `d\\|e` |";
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, PIPES, 0);
    assert_eq!(texts(&e, 2), ["a | b", "c"]);
    assert_eq!(texts(&e, 4), ["x|y", "d|e"]);
    assert!(!shown.iter().any(|t| t.contains('\\')), "{shown:?}");
    // The char after the pipe is two source chars past the `x`'s neighbour.
    let (at, want) = (spot(&e, 4, 0, 2), col(&e, 4, 0, 3));
    rig.click(&mut e, at);
    assert_eq!(e.caret(), (4, want));
}

#[test]
fn a_table_folds_away_with_its_section_and_comes_back() {
    for (note, first) in [("# Head\n| a | b |\n|---|---|\n| c | d |\n# Next\nx", 1), ("- item\n  | a | b |\n  |---|---|\n  | c | d |\nx", 1)] {
        let mut rig = Rig::new();
        let last = note.lines().count() - 1;
        let (mut e, _) = laid_out(&mut rig, note, last);
        assert!(rendered(&e, first), "{note:?}");
        e.toggle_fold(0);
        let shown = rig.frame(&mut e, vec![]);
        assert!((first..first + 3).all(|l| layout_of(&e).lines[l].hidden), "{note:?}");
        assert!(!shown.iter().any(|t| t == "c" || t == "d"), "{shown:?}");
        e.toggle_fold(0);
        let shown = rig.frame(&mut e, vec![]);
        assert!((first..first + 3).all(|l| rendered(&e, l) && !layout_of(&e).lines[l].hidden), "{note:?}");
        assert!(shown.iter().any(|t| t == "c") && shown.iter().any(|t| t == "d"), "{shown:?}");
    }
}

#[test]
fn run_on_a_code_block_below_a_table_still_runs() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "| a | b |\n|---|---|\n| c | d |\n\n```sh\nmake build\n```\nafter", 7);
    rig.calm(&mut e);
    let lay = layout_of(&e);
    let run = lay.run_button(0).expect("a Run button");
    assert!(run.top() >= lay.lines[2].top + lay.lines[2].height && run.top() >= lay.blocks[0].top());
    let at = run.center() + Vec2::new(lay.left, -e.scroll.pos);
    rig.click(&mut e, at);
    rig.calm(&mut e);
    assert_eq!(rig.ran, ["make build"]);
}

/// A finger's tap, long enough after the last one not to be a double tap.
fn tap(rig: &mut Rig, e: &mut Editor, at: Pos2) {
    rig.time += 1.0;
    rig.touch(e, TouchPhase::Start, at);
    rig.touch(e, TouchPhase::End, at);
    rig.frame(e, vec![]);
}

#[test]
fn a_tall_table_opens_and_closes_without_the_carets_row_moving() {
    let mut note: Vec<String> = (0..30).map(|i| format!("before {i}")).collect();
    note.push(String::new());
    let head = note.len();
    note.push("| description | availability | manufacturer | measurement | configuration |".to_owned());
    note.push("|---|---|---|---|---|".to_owned());
    note.extend((0..40).map(|i| format!("| row{i} | yes | workshop | metres | plain |")));
    note.push(String::new());
    let after = note.len();
    note.extend((0..40).map(|i| format!("after {i}")));

    let mut rig = Rig::new();
    rig.width = 360.0;
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, &note.join("\n"), 0);
    let row = head + 22;
    assert!(cell(&e, row, 1).at.y > cell(&e, row, 0).at.y, "row by row");

    let top = layout_of(&e).lines[row].top;
    e.scroll.set(top - 200.0);
    rig.frame(&mut e, vec![]);
    let at = spot(&e, row, 0, 1);
    let want = col(&e, row, 0, 1);
    let was = layout_of(&e).caret_rect(row, want).min.y - e.scroll.pos;
    tap(&mut rig, &mut e, at);
    assert_eq!(e.caret(), (row, want));
    assert!(raw(&e, row));
    let now = layout_of(&e).caret_rect(row, want).min.y - e.scroll.pos;
    assert!((now - was).abs() <= 1.0, "opening moved the caret's row from {was} to {now}");

    let line = after + 2;
    let top = layout_of(&e).lines[line].top;
    e.scroll.set(top - 400.0);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let at = Pos2::new(lay.left + 3.0, lay.lines[line].top + lay.lines[line].height / 2.0 - e.scroll.pos);
    // The tap's column is where the caret goes; its row's height before is what has to stay.
    let tapped = lay.at(3.0, lay.lines[line].top + lay.lines[line].height / 2.0).expect("a position");
    let was = lay.caret_rect(tapped.line, tapped.col).min.y - e.scroll.pos;
    tap(&mut rig, &mut e, at);
    assert_eq!(e.caret(), (tapped.line, tapped.col));
    assert_eq!(tapped.line, line);
    assert!(rendered(&e, row));
    let now = layout_of(&e).caret_rect(tapped.line, tapped.col).min.y - e.scroll.pos;
    assert!((now - was).abs() <= 1.0, "closing moved the caret's row from {was} to {now}");
}

#[test]
fn a_find_match_in_a_rendered_cell_is_highlighted() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, NOTE, 0);
    e.open_find();
    assert!(e.find_type("pear"));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.caret().0, 0, "the current match is the one before the table");
    assert!(rendered(&e, 5));
    let lay = layout_of(&e);
    let from = col(&e, 5, 0, 0);
    let rects = lay.selection_rects(Pos::new(5, from), Pos::new(5, from + 4));
    assert!(!rects.is_empty());
    let origin = Vec2::new(lay.left, -e.scroll.pos);
    for r in rects {
        let want = r.translate(origin);
        let near = |p: &Rect| (p.min - want.min).length() < 1.0 && (p.max - want.max).length() < 1.0;
        assert!(rig.rects.iter().any(near), "{want:?} not painted");
    }
}
