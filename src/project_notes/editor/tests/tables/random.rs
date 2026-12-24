//! Random tables in random panes: they are stacked, raw or rendered as a whole, nothing is cut
//! off or drawn over anything, and the pointer finds every char.

use std::ops::Range;

use egui::{Event, Key, PointerButton, Pos2, Vec2};

use super::{boxes, chars, raw, rendered};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, LineKind, Pos, table};
use crate::project_notes::editor::tests::rules::random::Rng;
use crate::project_notes::editor::tests::{CTRL, NONE, Rig, layout_of};
use crate::project_notes::editor::view::Hit;

const CASES: u64 = 60;
const WIDTHS: [f32; 5] = [200.0, 360.0, 500.0, 800.0, 1400.0];
const ZOOMS: [f32; 4] = [0.5, 1.0, 2.0, 3.0];
const CELLS: [&str; 16] = [
    "",
    "a",
    "b c",
    "12",
    "supercalifragilisticexpialidocious",
    "a long text that goes on and on, well past the width of any narrow pane there is",
    "**bold**",
    "**bold words** and more",
    "`code`",
    "`some longer code` here",
    "[link](https://a.example/b)",
    "see https://a.example/c",
    "x \\| y",
    "naïve café",
    "日本語のテキスト",
    "a -> b",
];
const PLAIN: [&str; 6] =
    ["plain words", "# Heading", "## Another **one**", "- item", "", "a longer paragraph that wraps over a narrow pane and then some"];

fn table_lines(r: &mut Rng) -> Vec<String> {
    let columns = 1 + r.below(7);
    let outer = r.below(3) != 0;
    let join = |cells: &[&str]| {
        // Without outer pipes, a line needs one inside, and no empty cell at either end.
        let open = outer || cells.len() < 2 || cells[0].is_empty() || cells[cells.len() - 1].is_empty();
        let inner = cells.join(" | ");
        if open { format!("| {inner} |") } else { inner }
    };
    let row = |r: &mut Rng, n: usize| {
        let cells: Vec<&str> = (0..n).map(|_| r.pick(&CELLS)).collect();
        join(&cells)
    };
    let mut lines = vec![row(r, columns)];
    let dashes: Vec<&str> = (0..columns).map(|_| r.pick(&["---", ":--", ":-:", "--:"])).collect();
    lines.push(join(&dashes));
    for _ in 0..r.below(6) {
        let n = match r.below(5) {
            0 => 1 + r.below(columns),
            1 => columns + 1 + r.below(2),
            _ => columns,
        };
        lines.push(row(r, n));
    }
    lines
}

fn note(r: &mut Rng) -> String {
    let mut lines = vec!["top".to_owned()];
    for _ in 0..1 + r.below(2) {
        for _ in 0..r.below(3) {
            lines.push(r.pick(&PLAIN).to_owned());
        }
        lines.push(String::new());
        lines.extend(table_lines(r));
        lines.push(String::new());
    }
    lines.push(r.pick(&PLAIN).to_owned());
    lines.join("\n")
}

fn tables(e: &Editor) -> Vec<Range<usize>> {
    let kinds = model::classify(&e.lines);
    let mut out: Vec<Range<usize>> = Vec::new();
    for (i, k) in kinds.iter().enumerate() {
        match out.last_mut() {
            _ if *k == LineKind::TableHead => out.push(i..i + 1),
            Some(t) if k.is_table() => t.end = i + 1,
            _ => {}
        }
    }
    out
}

/// Its header's cells are drawn as the first row's labels, below the header's own line.
fn labelled(e: &Editor, line: usize) -> bool {
    let v = &layout_of(e).lines[line];
    v.table.as_ref().is_some_and(|t| t.cells.iter().any(|c| c.at.y >= v.height))
}

fn check_stacked(e: &Editor, at: &str) {
    let lines = &layout_of(e).lines;
    for (i, v) in lines.iter().enumerate() {
        assert!(v.height.is_finite() && v.top.is_finite() && (v.hidden || v.height > 0.0), "line {i} is {} high\n{at}", v.height);
        if i > 0 {
            let end = lines[i - 1].top + lines[i - 1].height;
            assert!(v.top >= end - 0.01, "line {i} starts at {} above {end}\n{at}", v.top);
        }
    }
}

fn check_raw_or_rendered(e: &Editor, focused: bool, at: &str) {
    let (a, b) = e.selection().map_or((e.caret.line, e.caret.line), |(a, b)| (a.line, b.line));
    for t in tables(e) {
        let open = focused && a < t.end && b >= t.start;
        for l in t.clone() {
            assert!(if open { raw(e, l) } else { rendered(e, l) }, "line {l} of {t:?}: raw expected {open}\n{at}");
        }
    }
}

fn check_rendered(e: &Editor, at: &str) {
    let width = layout_of(e).width;
    for t in tables(e) {
        if raw(e, t.start) {
            continue;
        }
        for l in t.clone() {
            let line = layout_of(e).lines[l].table.as_ref().expect("rendered");
            let cols: Vec<Range<usize>> = line.cells.iter().map(|c| c.cols.clone()).collect();
            let want = if l == t.start + 1 { Vec::new() } else { table::cells(&e.lines[l]) };
            assert_eq!(cols, want, "the cells of line {l}\n{at}");
        }
        let all = boxes(e, t);
        for (i, (text, r)) in all.iter().enumerate() {
            assert!(r.left() >= -0.5 && r.right() <= width + 0.5, "{text:?} {r:?} is outside 0..{width}\n{at}");
            for (other, o) in &all[i + 1..] {
                assert!(!r.shrink(0.5).intersects(o.shrink(0.5)), "{text:?} {r:?} is over {other:?} {o:?}\n{at}");
            }
        }
    }
}

fn check_hits(e: &Editor, at: &str) {
    let lay = layout_of(e);
    for t in tables(e) {
        if raw(e, t.start) {
            continue;
        }
        for l in t.clone() {
            let v = &lay.lines[l];
            for (c, cell) in v.table.as_ref().expect("rendered").cells.iter().enumerate() {
                for (ch, r) in chars(cell.at, &cell.galley) {
                    if r.width() <= 0.0 {
                        continue;
                    }
                    let p = Vec2::new(v.x + r.left() + r.width() * 0.25, v.top + r.center().y);
                    let Some(Hit::Text(pos)) = lay.hit(p) else { panic!("no text at {ch:?} of cell {c} of line {l}\n{at}") };
                    let got = lay.caret_rect(pos.line, pos.col).min.x;
                    let want = v.x + r.left();
                    assert!(pos.line == l && (got - want).abs() <= 1.0, "{ch:?} of cell {c} of line {l}: {pos:?} at {got}, not {want}\n{at}");
                }
            }
        }
    }
}

/// Click a cell of a rendered table: the caret goes to its line and the table opens.
fn check_click(rig: &mut Rig, e: &mut Editor, r: &mut Rng, at: &str) {
    rig.focused = true;
    e.set_caret(0, 0);
    rig.frame(e, vec![]);
    rig.frame(e, vec![]);
    let cells: Vec<(usize, usize, Range<usize>)> = tables(e)
        .into_iter()
        .flat_map(|t| t.clone().map(move |l| (t.clone(), l)))
        // (An empty header drawn in a row has no text to click.)
        .filter(|(t, l)| !(*l == t.start && labelled(e, *l) && table::cells(&e.lines[*l]).iter().any(|c| c.is_empty())))
        .flat_map(|(t, l)| {
            let n = layout_of(e).lines[l].table.as_ref().map_or(0, |line| line.cells.len());
            (0..n).map(move |c| (l, c, t.clone()))
        })
        .collect();
    if cells.is_empty() {
        return;
    }
    let (l, c, t) = cells[r.below(cells.len())].clone();
    let local = |e: &Editor| {
        let v = &layout_of(e).lines[l];
        let cell = &v.table.as_ref().expect("rendered").cells[c];
        let spot = chars(cell.at, &cell.galley)
            .first()
            .map_or(cell.at + Vec2::new(1.0, cell.galley.size().y / 2.0), |(_, r)| Vec2::new(r.left() + r.width() * 0.25, r.center().y));
        Vec2::new(v.x, v.top) + spot
    };
    let y = local(e).y;
    e.scroll.set((y - 300.0).max(0.0));
    rig.frame(e, vec![]);
    let p = local(e);
    let screen = Pos2::new(layout_of(e).left + p.x, p.y - e.scroll.pos);
    // (The scrollbar's clicks are its own.)
    if !(1.0..599.0).contains(&screen.y) || screen.x >= rig.width - 16.0 {
        return;
    }
    let text = e.text();
    rig.time += 1.0;
    let press = |pressed| Event::PointerButton { pos: screen, button: PointerButton::Primary, pressed, modifiers: NONE };
    for events in [vec![Event::PointerMoved(screen)], vec![press(true)], vec![press(false)], vec![]] {
        rig.frame(e, events);
    }
    assert_eq!(e.text(), text, "a click changed the text\n{at}");
    assert_eq!(e.caret.line, l, "a click on cell {c} of line {l} at {screen:?}\n{at}");
    assert!(t.clone().all(|l| raw(e, l)), "the table {t:?} is not open after a click\n{at}");
}

/// The pane losing and getting the focus opens and closes tables: the text at the top of the view,
/// or the caret when it is in view, stays.
fn check_still(rig: &mut Rig, e: &mut Editor, r: &mut Rng, at: &str) {
    let max = |e: &Editor| (layout_of(e).height - 600.0).max(0.0);
    e.scroll.set(max(e) * r.below(100) as f32 / 100.0);
    rig.frame(e, vec![]);
    for _ in 0..2 {
        let lay = layout_of(e);
        let y = |e: &Editor, p: Pos| layout_of(e).caret_rect(p.line, p.col).min.y - e.scroll.pos;
        let caret = Some(e.caret).filter(|c| (0.0..600.0).contains(&y(e, *c)));
        let pos = caret.or_else(|| lay.at(0.0, e.scroll.pos)).expect("a line");
        let was = y(e, pos);
        rig.focused = !rig.focused;
        rig.frame(e, vec![]);
        // (Unless the note ends there.)
        let held = e.scroll.pos <= 0.5 || e.scroll.pos >= max(e) - 0.5;
        assert!(held || (y(e, pos) - was).abs() <= 1.0, "{pos:?} went from {was} to {}\n{at}", y(e, pos));
    }
}

/// Bold over everything leaves every table the shape it had, and undo the text.
fn check_bold(e: &mut Editor, at: &str) {
    let shape = |e: &Editor| -> Vec<(LineKind, usize)> {
        let kinds = model::classify(&e.lines);
        kinds.into_iter().zip(&e.lines).filter(|(k, _)| k.is_table()).map(|(k, l)| (k, table::cells(l).len())).collect()
    };
    let (text, was) = (e.text(), shape(e));
    e.select_all();
    e.key(Key::B, CTRL);
    assert_eq!(shape(e), was, "after bold: {}\n{at}", e.text());
    if e.text() != text {
        e.undo();
    }
    assert_eq!(e.text(), text, "bold undone\n{at}");
}

fn run(quarter: u64) {
    let mut rig = Rig::new();
    for case in 0..CASES {
        let seed = quarter * CASES + case + 1;
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let text = note(&mut r);
        rig.width = r.pick(&WIDTHS);
        rig.zoom = r.pick(&ZOOMS);
        rig.focused = r.below(3) != 0;
        let at = format!("seed {seed}, width {}, zoom {}, focused {}:\n{text}", rig.width, rig.zoom, rig.focused);
        let mut e = Editor::new(&text);
        let lines = e.lines.len();
        // Outside the tables half the time, so that they are rendered.
        let spot = |r: &mut Rng, e: &Editor| {
            let line = r.below(lines);
            Pos::new(line, r.below(e.lines[line].chars().count() + 1))
        };
        if r.below(2) == 0 {
            let to = spot(&mut r, &e);
            e.set_caret(to.line, to.col);
            if r.below(4) == 0 {
                let to = spot(&mut r, &e);
                e.move_to(to, true);
            }
        }
        rig.frame(&mut e, vec![]);
        rig.frame(&mut e, vec![]);
        check_stacked(&e, &at);
        check_raw_or_rendered(&e, rig.focused, &at);
        check_rendered(&e, &at);
        check_hits(&e, &at);
        check_still(&mut rig, &mut e, &mut r, &at);
        check_click(&mut rig, &mut e, &mut r, &at);
        check_bold(&mut e, &at);
    }
}

#[test]
fn random_tables_hold_1() {
    run(0);
}

#[test]
fn random_tables_hold_2() {
    run(1);
}

#[test]
fn random_tables_hold_3() {
    run(2);
}

#[test]
fn random_tables_hold_4() {
    run(3);
}
