//! A table with the caret elsewhere: each of its lines as cells in a grid ([`lay_out`]). Columns are
//! as wide as their text where the pane has the room, else the text wraps in narrower ones. Where
//! even their words don't fit (many columns, a phone), each row is shown by itself instead: a
//! column's header, small, above the row's text for it. So nothing is cut off or scrolls sideways.

use std::ops::Range;
use std::sync::Arc;

use egui::text::CCursor;
use egui::{Galley, Painter, Pos2, Rect, Vec2};

use crate::project_notes::editor::model::inline::{self, Span};
use crate::project_notes::editor::model::{LineKind, table};
use crate::project_notes::editor::view::line::idx_rects;
use crate::project_notes::editor::view::sizes::*;
use crate::project_notes::editor::view::text::{Look, ascent, build, font, look, lower, seat};
use crate::ui::theme::Theme;

/// One cell, laid out. Positions are from its line's top left.
pub struct Cell {
    /// Where its text is.
    pub at: Vec2,
    pub galley: Arc<Galley>,
    /// How far below where the galley has them its letters are drawn.
    pub drop: f32,
    /// The pieces of its text as shown; their places are from the cell's first column.
    pub spans: Vec<Span>,
    /// Galley char ranges of inline code.
    pub codes: Vec<Range<usize>>,
    /// Galley char ranges of links, to underline.
    pub links: Vec<Range<usize>>,
    /// The columns of its text in the source line.
    pub cols: Range<usize>,
    /// Its place in the grid: a click there is the cell's.
    area: Rect,
}

/// A table's line, laid out.
#[derive(Default)]
pub struct TableLine {
    pub height: f32,
    /// None in the line of dashes.
    pub cells: Vec<Cell>,
    /// The headers above the cells of a row shown by itself. The first row's are the header line's
    /// own cells.
    pub labels: Vec<(Vec2, Arc<Galley>)>,
    /// [`Cell::drop`] for the labels.
    pub label_drop: f32,
    /// The x of each upright line.
    edges: Vec<f32>,
    /// The width of the table.
    width: f32,
    /// The opacity of the lines across it at its top and bottom.
    across: (f32, f32),
}

impl Cell {
    fn col_to_idx(&self, col: usize) -> usize {
        inline::shown_col(&self.spans, col.clamp(self.cols.start, self.cols.end) - self.cols.start)
    }
}

impl TableLine {
    /// The cell `at` is in, or the nearest.
    pub(super) fn cell_near(&self, at: Pos2) -> Option<&Cell> {
        let far = |c: &Cell| c.area.distance_sq_to_pos(at);
        self.cells.iter().min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// The source column at `at`.
    pub(super) fn col_at(&self, at: Pos2) -> Option<usize> {
        let c = self.cell_near(at)?;
        let idx = c.galley.cursor_from_pos((at - c.at).to_vec2()).index;
        Some((c.cols.start + inline::source_col(&c.spans, idx)).min(c.cols.end))
    }

    /// The bar of a caret at source column `col`, at least `pitch` tall: in the first cell that
    /// doesn't end before it.
    pub(super) fn caret_rect(&self, col: usize, pitch: f32) -> Option<Rect> {
        let c = self.cells.iter().find(|c| col <= c.cols.end).or(self.cells.last())?;
        let cursor = CCursor { index: c.col_to_idx(col), prefer_next_row: true };
        let r = c.galley.pos_from_cursor(cursor);
        // (Which leaves out where `align` moved the row to.)
        let place = c.galley.layout_from_cursor(cursor);
        let x = c.galley.rows.get(place.row).map_or(r.min.x, |row| row.pos.x + row.x_offset(place.column));
        let min = Pos2::new(x, r.min.y) + c.at;
        Some(Rect::from_min_max(min, Pos2::new(min.x, min.y + r.height().max(pitch))))
    }

    /// The rects over the text of source columns `from..to`.
    pub(super) fn rects(&self, from: usize, to: usize) -> Vec<Rect> {
        let mut out = Vec::new();
        for c in self.cells.iter().filter(|c| from < c.cols.end && to > c.cols.start) {
            let rects = idx_rects(&c.galley, c.col_to_idx(from), c.col_to_idx(to));
            out.extend(rects.into_iter().map(|r| r.translate(c.at)));
        }
        out
    }

    /// The table's lines around and between this line's cells.
    pub(super) fn paint_lines(&self, p: &Painter, origin: Pos2, t: &Theme, zoom: f32) {
        let thick = RULE_WIDTH * zoom;
        let fill = |r: Rect, alpha: f32| {
            if alpha > 0.0 {
                p.rect_filled(r.translate(origin.to_vec2()), 0.0, t.text_dim.gamma_multiply(alpha));
            }
        };
        let across = |y: f32| Rect::from_min_size(Pos2::new(0.0, y), Vec2::new(self.width, thick));
        fill(across(0.0), self.across.0);
        fill(across(self.height - thick), self.across.1);
        for &x in &self.edges {
            let x = x.min(self.width - thick);
            fill(Rect::from_min_size(Pos2::new(x, 0.0), Vec2::new(thick, self.height)), TABLE_LINE_ALPHA);
        }
    }
}

/// The widths of the columns in `room`, from how wide each one's text is and the least it can take;
/// `None` when they don't fit.
fn fit(natural: &[f32], least: &[f32], room: f32) -> Option<Vec<f32>> {
    let (all, needed): (f32, f32) = (natural.iter().sum(), least.iter().sum());
    if all <= room {
        return Some(natural.to_vec());
    }
    if needed > room {
        // One column has nothing to gain by being shown otherwise.
        return (natural.len() == 1).then(|| vec![room.max(MIN_WRAP)]);
    }
    // (`all > room >= needed`, so there is something to share out.)
    let share = (room - needed) / (all - needed);
    Some(natural.iter().zip(least).map(|(n, l)| l + (n - l) * share).collect())
}

/// The width of the longest word in `g`, which is not wrapped.
fn longest_word(g: &Galley) -> f32 {
    let (mut from, mut longest) = (None, 0.0_f32);
    for glyph in g.rows.iter().flat_map(|r| &r.glyphs) {
        if glyph.chr.is_whitespace() {
            from = None;
            continue;
        }
        let start = *from.get_or_insert(glyph.pos.x);
        longest = longest.max(glyph.pos.x + glyph.advance_width - start);
    }
    longest
}

/// Move the rows of a cell `width` wide to their side of it, by whole pixels (of which a point has
/// `ppp`): between two, text is blurred.
fn align(g: &mut Arc<Galley>, side: table::Align, width: f32, ppp: f32) {
    let part = match side {
        table::Align::Left => return,
        table::Align::Center => 0.5,
        table::Align::Right => 1.0,
    };
    let g = Arc::make_mut(g);
    for row in &mut g.rows {
        // Without the space a wrapped row ends in.
        let last = row.glyphs.iter().rev().find(|c| !c.chr.is_whitespace());
        let text = last.map_or(0.0, |c| c.pos.x + c.advance_width);
        row.pos.x = ((width - text) * part * ppp).floor().max(0.0) / ppp;
    }
    g.rect.max.x = g.rect.max.x.max(width);
    g.mesh_bounds.max.x = g.mesh_bounds.max.x.max(width);
}

/// A table being laid out.
struct Table<'a> {
    p: &'a Painter,
    lines: &'a [String],
    t: &'a Theme,
    width: f32,
    zoom: f32,
    /// By line, its cells' columns in the source.
    cells: Vec<Vec<Range<usize>>>,
    aligns: Vec<table::Align>,
}

/// The lines of a table (its header, its dashes, its rows), laid out in `width`. A row with more
/// cells than the header has them shown, in columns without one.
pub(super) fn lay_out(p: &Painter, lines: &[String], t: &Theme, width: f32, zoom: f32) -> Vec<TableLine> {
    let cells = lines.iter().map(|l| table::cells(l)).collect();
    let aligns = lines.get(1).and_then(|l| table::aligns(l)).unwrap_or_default();
    let table = Table { p, lines, t, width, zoom, cells, aligns };
    let em = BODY_FONT * zoom;
    let mut natural: Vec<f32> = Vec::new();
    let mut least: Vec<f32> = Vec::new();
    for n in (0..lines.len()).filter(|n| *n != 1) {
        for c in 0..table.cells[n].len() {
            if natural.len() <= c {
                natural.push(0.0);
                least.push(0.0);
            }
            let g = table.cell(n, c, &table.look(n), f32::INFINITY).galley;
            // (A hair more than the text, which wraps at exactly its width.)
            let wide = g.size().x + 1.0;
            let word = (longest_word(&g) + 1.0).clamp(TABLE_LEAST * em, TABLE_WORD * em);
            natural[c] = natural[c].max(wide);
            least[c] = least[c].max(word.min(wide));
        }
    }
    let room = width - 2.0 * TABLE_PAD * zoom * natural.len() as f32;
    match fit(&natural, &least, room) {
        Some(widths) => table.grid(&widths),
        None => table.row_by_row(),
    }
}

impl Table<'_> {
    fn look(&self, line: usize) -> Look {
        look(if line == 0 { LineKind::TableHead } else { LineKind::TableRow }, self.t, self.zoom)
    }

    /// Cell `c` of `line`, its text wrapped at `wrap`, not placed yet.
    fn cell(&self, line: usize, c: usize, l: &Look, wrap: f32) -> Cell {
        let cols = self.cells[line][c].clone();
        let text: String = self.lines[line].chars().skip(cols.start).take(cols.len()).collect();
        let b = build(LineKind::TableRow, &text, 0..0, l, self.t, wrap, None);
        let mut galley = self.p.layout_job(b.job);
        if !b.codes.is_empty() {
            let drop = ascent(self.p, font(l, false, false)) - ascent(self.p, font(l, false, true));
            lower(&mut galley, &b.codes, drop);
        }
        Cell { at: Vec2::ZERO, galley, drop: seat(self.p, l).drop, spans: b.spans, codes: b.codes, links: b.links, cols, area: Rect::NOTHING }
    }

    /// The line of dashes: the rule under the header.
    fn rule(&self, width: f32) -> TableLine {
        TableLine { height: RULE_WIDTH * self.zoom, width, across: (RULE_ALPHA, 0.0), ..TableLine::default() }
    }

    /// In columns `widths` wide.
    fn grid(&self, widths: &[f32]) -> Vec<TableLine> {
        let (pad, pad_y) = (TABLE_PAD * self.zoom, TABLE_PAD_Y * self.zoom);
        let mut edges = vec![0.0];
        let mut width = 0.0;
        for w in widths {
            width += w + 2.0 * pad;
            edges.push(width);
        }
        let line = |n: usize| {
            if n == 1 {
                return self.rule(width);
            }
            let l = self.look(n);
            let mut cells: Vec<Cell> = (0..self.cells[n].len()).map(|c| self.cell(n, c, &l, widths[c])).collect();
            let height = cells.iter().map(|c| c.galley.size().y).fold(l.lh, f32::max) + 2.0 * pad_y;
            for (c, cell) in cells.iter_mut().enumerate() {
                align(&mut cell.galley, self.aligns.get(c).copied().unwrap_or_default(), widths[c], self.p.pixels_per_point());
                cell.at = Vec2::new(edges[c] + pad, pad_y);
                cell.area = Rect::from_min_max(Pos2::new(edges[c], 0.0), Pos2::new(edges[c + 1], height));
            }
            let across = if n == 0 { (TABLE_LINE_ALPHA, 0.0) } else { (0.0, TABLE_LINE_ALPHA) };
            TableLine { height, cells, edges: edges.clone(), width, across, ..TableLine::default() }
        };
        (0..self.lines.len()).map(line).collect()
    }

    /// Each row by itself, its cells below one another under their headers.
    fn row_by_row(&self) -> Vec<TableLine> {
        let (width, zoom) = (self.width, self.zoom);
        let pad_y = TABLE_PAD_Y * zoom;
        let head = self.look(0);
        let small = Look { size: head.size * TABLE_LABEL, lh: head.lh * TABLE_LABEL, color: self.t.text_dim, ..head };
        let label = |c: usize| (c < self.cells[0].len()).then(|| self.cell(0, c, &small, width));
        let place = |cell: &mut Cell, y: f32| {
            cell.at = Vec2::new(0.0, y);
            cell.area = Rect::from_min_size(Pos2::new(0.0, y), Vec2::new(width, cell.galley.size().y));
        };
        // The header and the dashes take a rule's room, and no less: a line that takes none is
        // never seen as read.
        let thin = RULE_WIDTH * zoom;
        let mut header = TableLine { height: thin, width, ..TableLine::default() };
        let mut rows = Vec::new();
        for n in 2..self.lines.len() {
            let l = self.look(n);
            let mut row = TableLine { width, across: (0.0, TABLE_LINE_ALPHA), ..TableLine::default() };
            let mut y = pad_y;
            for c in 0..self.cells[n].len().max(self.cells[0].len()) {
                let mut cell = (c < self.cells[n].len()).then(|| self.cell(n, c, &l, width));
                let empty = cell.as_ref().is_none_or(|c| c.cols.is_empty());
                // The first row's labels are the header itself, so they all show.
                if let Some(mut label) = label(c).filter(|_| n == 2 || !empty) {
                    let tall = label.galley.size().y;
                    if n == 2 {
                        place(&mut label, y + 2.0 * thin);
                        header.cells.push(label);
                    } else {
                        row.label_drop = label.drop;
                        row.labels.push((Vec2::new(0.0, y), label.galley));
                    }
                    y += tall;
                }
                if let Some(cell) = &mut cell {
                    place(cell, y);
                    if !empty {
                        y += cell.galley.size().y + pad_y;
                    }
                }
                row.cells.extend(cell);
            }
            row.height = y.max(l.lh) + pad_y;
            rows.push(row);
        }
        if rows.is_empty() {
            let mut y = pad_y;
            for mut cell in (0..self.cells[0].len()).filter_map(label) {
                place(&mut cell, y);
                y += cell.galley.size().y;
                header.cells.push(cell);
            }
            header.height = y + pad_y;
        }
        [header, self.rule(width)].into_iter().chain(rows).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn columns_fit_or_shrink_to_their_words_or_dont() {
        assert_eq!(fit(&[50.0, 100.0], &[20.0, 30.0], 150.0), Some(vec![50.0, 100.0]), "as wide as their text");
        assert_eq!(fit(&[50.0, 100.0], &[20.0, 30.0], 100.0), Some(vec![35.0, 65.0]), "the room beyond the words is shared out");
        assert_eq!(fit(&[50.0, 100.0], &[20.0, 30.0], 50.0), Some(vec![20.0, 30.0]));
        assert_eq!(fit(&[50.0, 100.0], &[20.0, 30.0], 49.0), None);
        assert_eq!(fit(&[500.0], &[60.0], 40.0), Some(vec![40.0]), "one column is never shown by rows");
    }
}
