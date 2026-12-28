//! Where things are in a [`Layout`]: the char or link at a point, the caret's bar, a selection's rects,
//! the fold arrows and code block buttons, and how the caret moves by visual rows. All in the column's
//! own coordinates.

use std::ops::Range;

use egui::text::CCursor;
use egui::{Galley, Pos2, Rect, Vec2};

use crate::project_notes::editor::model::inline::Span;
use crate::project_notes::editor::model::{LineKind, Pos};
use crate::project_notes::editor::view::layout::Layout;
use crate::project_notes::editor::view::line::{LineView, idx_rects};
use crate::project_notes::editor::view::sizes::*;

/// What a point is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// A task's checkbox (the line).
    Box(usize),
    /// The fold arrow of a line.
    Fold(usize),
    /// The dots after a folded line.
    Dots(usize),
    Text(Pos),
}

/// The rows of a galley: each one's first char, its char count and its centre y.
fn rows(g: &Galley) -> Vec<(usize, usize, f32)> {
    let mut start = 0;
    g.rows
        .iter()
        .map(|r| {
            let row = (start, r.glyphs.len(), r.rect().center().y);
            start += r.char_count_including_newline();
            row
        })
        .collect()
}

/// Which row holds char `idx`: a char at a wrap belongs to the row it starts.
fn row_of(rows: &[(usize, usize, f32)], idx: usize) -> usize {
    rows.iter().rposition(|(start, _, _)| *start <= idx).unwrap_or(0)
}

/// The address of the link that is at `at` in `g`, the text of `spans`: its place among theirs.
fn link_in(g: &Galley, spans: &[Span], at: Pos2) -> Option<(usize, usize)> {
    let under = |a: usize, b: usize| idx_rects(g, a, b).iter().any(|r| r.contains(at));
    let mut idx = 0;
    for s in spans {
        let (from, n) = (idx, s.text.chars().count());
        idx += n;
        if !under(from, idx) {
            continue;
        }
        return s.link.or_else(|| {
            let col = s.src.start + (0..n).find(|k| under(from + k, from + k + 1))?;
            spans.iter().filter_map(|s| s.link).find(|(a, b)| (*a..*b).contains(&col))
        });
    }
    None
}

impl Layout {
    /// The nearest line that takes room, to the point `pos` (column coordinates).
    fn line_near(&self, pos: Vec2) -> Option<usize> {
        // The header's cells of a table shown row by row are among the first row's.
        let on_head = |v: &LineView| {
            let at = pos.to_pos2() - Vec2::new(v.x, v.top);
            let mut cells = v.table.iter().flat_map(|t| &t.cells);
            v.kind == LineKind::TableHead && !v.hidden && cells.any(|c| Rect::from_min_size(c.at.to_pos2(), c.galley.size()).contains(at))
        };
        if let Some(head) = self.lines.iter().position(on_head) {
            return Some(head);
        }
        let y = pos.y;
        // In the row a code block gives its buttons, above its text: its first code line.
        let mut blocks = self.blocks.iter().zip(&self.block_code).filter(|(_, code)| !code.is_empty());
        if let Some((_, code)) = blocks.find(|(b, code)| y >= b.top() && y < self.lines[code.start - 1].top) {
            return Some(code.start);
        }
        let dist = |v: &LineView| if y < v.top { v.top - y } else { (y - (v.top + v.height)).max(0.0) };
        let mut best: Option<(usize, f32)> = None;
        for (i, v) in self.lines.iter().enumerate().filter(|(_, v)| !v.hidden) {
            let d = dist(v);
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((i, d));
            }
        }
        best.map(|(i, _)| i)
    }

    /// The link whose text, or address where that shows, is under `pos` (column coordinates): its
    /// line and the columns of its address.
    pub fn link_at(&self, pos: Vec2) -> Option<(usize, Range<usize>)> {
        let line = self.line_near(pos)?;
        let v = &self.lines[line];
        let at = (pos - Vec2::new(v.x, v.top)).to_pos2();
        if let Some(cell) = v.table.as_ref().and_then(|t| t.cell_near(at)) {
            let (a, b) = link_in(&cell.galley, &cell.spans, at - cell.at)?;
            return Some((line, cell.cols.start + a..cell.cols.start + b));
        }
        // (Code and a raw table have no spans, so no links.)
        let (a, b) = link_in(v.galley.as_ref()?, &v.spans, at)?;
        Some((line, v.marker + a..v.marker + b))
    }

    /// The char under `pos` (column coordinates) of a table that shows its source: its line and
    /// column.
    pub fn table_source_at(&self, pos: Vec2) -> Option<(usize, usize)> {
        let line = self.line_near(pos)?;
        let v = &self.lines[line];
        let g = v.galley.as_ref().filter(|_| v.raw && v.kind.is_table())?;
        let at = (pos - Vec2::new(v.x, v.top)).to_pos2();
        let col = (0..v.len).find(|&col| idx_rects(g, col, col + 1).iter().any(|r| r.contains(at)))?;
        Some((line, col))
    }

    /// The column in `line` at the point `pos` (column coordinates).
    pub fn col_at(&self, line: usize, pos: Vec2) -> usize {
        let v = &self.lines[line];
        // Left of the text on the first row is in the shown marker.
        if let (Some(g), Some(left)) = (&v.lead, v.lead_left())
            && pos.x < v.x
            && pos.y < v.top + v.pitch
        {
            return g.cursor_from_pos(Vec2::new(pos.x - left, g.size().y / 2.0)).index.min(v.marker);
        }
        if let Some(col) = v.table.as_ref().and_then(|t| t.col_at((pos - Vec2::new(v.x, v.top)).to_pos2())) {
            return col;
        }
        match &v.galley {
            Some(g) => v.idx_to_col(g.cursor_from_pos(pos - Vec2::new(v.x, v.top)).index),
            None => v.marker.min(v.len),
        }
    }

    /// The fold arrow of `line`, in column coordinates: left of a heading's text or of a list
    /// item's marker. `None` when there is nothing to fold, or the marker the caret is in leaves
    /// no room.
    pub fn fold_arrow(&self, line: usize) -> Option<Rect> {
        let v = self.lines.get(line).filter(|v| v.fold.is_some() && !v.hidden)?;
        let z = v.zoom;
        let (base, gap) = match v.kind {
            LineKind::Heading(_) => (0.0, ARROW_GAP * z),
            _ => (v.step * v.level as f32, 0.0),
        };
        // Zoomed in, the margin (which doesn't grow) can be too small for it: it shrinks to fit.
        let fit = ((self.left + base - EDGE) / (ARROW * z + gap)).clamp(0.0, 1.0);
        let side = ARROW * z * fit;
        let mut right = base - gap * fit;
        if let Some(lead) = v.lead_left().filter(|_| !v.lead_yields) {
            right = right.min(lead - ARROW_GAP * z);
            if self.left + right - side < 0.0 {
                return None;
            }
        }
        Some(Rect::from_min_size(Pos2::new(right - side, v.top + v.seat.middle - side / 2.0), Vec2::splat(side)))
    }

    /// The `…` after the text of a folded `line`, in column coordinates.
    pub fn fold_dots(&self, line: usize) -> Option<Rect> {
        let v = self.lines.get(line).filter(|v| !v.hidden)?;
        let size = v.dots.as_ref()?.size();
        let end = self.caret_rect(line, v.len).min;
        // After a full row, nearer the text, to stay in the pane.
        let x = (end.x + DOTS_GAP * v.zoom).min(self.width + self.left - EDGE - size.x);
        Some(Rect::from_min_size(Pos2::new(x, end.y + (v.pitch - size.y) / 2.0), size))
    }

    /// What `pos` (column coordinates) is on.
    pub fn hit(&self, pos: Vec2) -> Option<Hit> {
        let at = pos.to_pos2();
        for (i, v) in self.lines.iter().enumerate() {
            if v.checkbox().is_some_and(|r| r.expand(BOX_SLOP).contains(at)) {
                return Some(Hit::Box(i));
            }
        }
        for (i, v) in self.lines.iter().enumerate().filter(|(_, v)| v.fold.is_some()) {
            let arrow = self.fold_arrow(i).is_some_and(|r| {
                // Not over the text, which is near when the arrow has shrunk to fit.
                let (left, right) = (r.left() - ARROW_SLOP.0 * v.zoom, (r.right() + ARROW_SLOP.1 * v.zoom).min(v.x));
                Rect::from_min_max(Pos2::new(left, v.top), Pos2::new(right, v.top + v.pitch)).contains(at)
            });
            if arrow {
                return Some(Hit::Fold(i));
            }
            if self.fold_dots(i).is_some_and(|r| r.expand(DOTS_SLOP * v.zoom).contains(at)) {
                return Some(Hit::Dots(i));
            }
        }
        let line = self.line_near(pos)?;
        Some(Hit::Text(Pos::new(line, self.col_at(line, pos))))
    }

    /// Code block `block`'s Copy button, in column coordinates: inset from the block's top-right
    /// corner.
    pub fn copy_button(&self, block: usize) -> Rect {
        let b = self.blocks[block];
        let (side, inset) = (COPY_SIZE * self.zoom, COPY_INSET * self.zoom);
        Rect::from_min_size(Pos2::new(b.right() - inset - side, b.top() + inset), Vec2::splat(side))
    }

    /// Whether code block `block` has buttons: it has code, and takes the room for one (a block
    /// folded away takes none).
    pub(super) fn has_buttons(&self, block: usize) -> bool {
        !self.block_code[block].is_empty() && self.blocks[block].height() >= (COPY_INSET + COPY_SIZE) * self.zoom
    }

    /// Code block `block`'s Run button, left of its Copy button; `None` for one that has none.
    pub fn run_button(&self, block: usize) -> Option<Rect> {
        self.block_run.get(block)?.as_ref()?;
        let copy = self.copy_button(block);
        let right = copy.left() - BUTTON_GAP * self.zoom;
        Some(Rect::from_min_max(Pos2::new(right - RUN_WIDTH * self.zoom, copy.top()), Pos2::new(right, copy.bottom())))
    }

    /// Where a press is on the Copy button of `block`: by finger it is larger, but only to the
    /// middle of the gap to a Run button.
    pub(in crate::project_notes::editor) fn copy_hit(&self, block: usize, touch: bool) -> Rect {
        let button = self.copy_button(block);
        if !touch {
            return button;
        }
        let mut r = button.expand(COPY_INSET * self.zoom);
        if self.run_button(block).is_some() {
            r.min.x = r.min.x.max(button.left() - BUTTON_GAP / 2.0 * self.zoom);
        }
        r
    }

    /// [`copy_hit`](Self::copy_hit) for the Run button.
    pub(in crate::project_notes::editor) fn run_hit(&self, block: usize, touch: bool) -> Option<Rect> {
        let button = self.run_button(block)?;
        if !touch {
            return Some(button);
        }
        let mut r = button.expand(COPY_INSET * self.zoom);
        r.max.x = r.max.x.min(button.right() + BUTTON_GAP / 2.0 * self.zoom);
        Some(r)
    }

    /// Whether `r` (column coordinates) is over a row of text in code block `block`.
    pub(super) fn covers_text(&self, block: usize, r: Rect) -> bool {
        let span = self.blocks[block].y_range();
        self.lines
            .iter()
            .filter(|v| !v.hidden && span.contains(v.top))
            .any(|v| v.galley.as_ref().is_some_and(|g| g.rows.iter().any(|row| row.rect().translate(Vec2::new(v.x, v.top)).intersects(r))))
    }

    /// The caret's bar at `col` of `line`.
    pub fn caret_rect(&self, line: usize, col: usize) -> Rect {
        let v = &self.lines[line.min(self.lines.len() - 1)];
        if col < v.marker
            && let Some(x) = v.lead_x(col)
        {
            return Rect::from_min_max(Pos2::new(x, v.top), Pos2::new(x, v.top + v.pitch));
        }
        if let Some(r) = v.table.as_ref().and_then(|t| t.caret_rect(col, v.pitch)) {
            return r.translate(Vec2::new(v.x, v.top));
        }
        match &v.galley {
            Some(g) => {
                let r = g.pos_from_cursor(CCursor { index: v.col_to_idx(col), prefer_next_row: true });
                // At least the line's pitch tall, whatever the galley's own metrics say (an empty
                // row has the font's, not the line's).
                let (top, h) = (v.top + r.min.y, r.height().max(v.pitch));
                Rect::from_min_max(Pos2::new(v.x + r.min.x, top), Pos2::new(v.x + r.min.x, top + h))
            }
            None => Rect::from_min_max(Pos2::new(v.x, v.top), Pos2::new(v.x, v.top + v.height)),
        }
    }

    /// Where a char at the start of the first row of `line` and one on its last row are,
    /// in y: for entering a line from above or below. In a table's line, those of the cell at `x`.
    fn edge_y(&self, line: usize, last: bool, x: f32) -> f32 {
        let v = &self.lines[line];
        let edge = Pos2::new(x - v.x, if last { v.height } else { 0.0 });
        if let Some(c) = v.table.as_ref().and_then(|t| t.cell_near(edge)) {
            let r = rows(&c.galley);
            let row = if last { r.last() } else { r.first() };
            return v.top + c.at.y + row.map_or(v.pitch / 2.0, |r| r.2);
        }
        match &v.galley {
            Some(g) => {
                let r = rows(g);
                v.top + r.get(if last { r.len().saturating_sub(1) } else { 0 }).map_or(v.pitch / 2.0, |r| r.2)
            }
            None => v.top + v.pitch / 2.0,
        }
    }

    /// The char `dir` rows (-1 up, 1 down) from `from`, as near `x` as it gets.
    pub fn vertical(&self, from: Pos, dir: i32, x: f32) -> Option<Pos> {
        let v = self.lines.get(from.line)?;
        if let Some(g) = &v.galley {
            let r = rows(g);
            let now = row_of(&r, v.col_to_idx(from.col));
            let to = now as i64 + i64::from(dir);
            if let Some(row) = usize::try_from(to).ok().and_then(|t| r.get(t)) {
                let at = Vec2::new(x, v.top + row.2);
                return Some(Pos::new(from.line, self.col_at(from.line, at)));
            }
        }
        let next = if dir < 0 {
            (0..from.line).rev().find(|i| !self.lines[*i].hidden)?
        } else {
            (from.line + 1..self.lines.len()).find(|i| !self.lines[*i].hidden)?
        };
        let at = Vec2::new(x, self.edge_y(next, dir < 0, x));
        Some(Pos::new(next, self.col_at(next, at)))
    }

    /// The char nearest `x` (column coordinates) at content height `y`.
    pub fn at(&self, x: f32, y: f32) -> Option<Pos> {
        let line = self.line_near(Vec2::new(x, y))?;
        Some(Pos::new(line, self.col_at(line, Vec2::new(x, y))))
    }

    /// The first and last col of the row holding `col`; the last is before a wrap's space.
    pub fn row_bounds(&self, line: usize, col: usize) -> Option<(usize, usize)> {
        let v = self.lines.get(line)?;
        let g = v.galley.as_ref()?;
        let r = rows(g);
        let row = row_of(&r, v.col_to_idx(col));
        let (start, n, _) = r[row];
        let end = if row + 1 < r.len() { start + n.saturating_sub(1) } else { start + n };
        let first = if row == 0 { 0 } else { v.idx_to_col(start) };
        let last = if row + 1 == r.len() { v.len } else { v.idx_to_col(end) };
        Some((first, last))
    }

    /// The rects that highlight the text from `a` to `b` (`a` first), a stub at a line's end
    /// where the selection goes on to the next.
    pub fn selection_rects(&self, a: Pos, b: Pos) -> Vec<Rect> {
        let mut out = Vec::new();
        for line in a.line..=b.line.min(self.lines.len().saturating_sub(1)) {
            let v = &self.lines[line];
            if v.hidden {
                continue;
            }
            let from = if line == a.line { a.col } else { 0 };
            let (to, goes_on) = if line == b.line { (b.col, false) } else { (v.len, true) };
            let off = Vec2::new(v.x, v.top);
            let marked = to.min(v.marker);
            if from < marked
                && let (Some(x0), Some(x1)) = (v.lead_x(from), v.lead_x(marked))
            {
                out.push(Rect::from_min_max(Pos2::new(x0, v.top), Pos2::new(x1, v.top + v.pitch)));
            }
            let text = v.galley.iter().flat_map(|g| idx_rects(g, v.col_to_idx(from), v.col_to_idx(to)));
            let cells = v.table.iter().flat_map(|t| t.rects(from, to));
            out.extend(text.chain(cells).map(|r| r.translate(off)));
            if goes_on {
                let end = self.caret_rect(line, v.len);
                out.push(Rect::from_min_max(end.min, Pos2::new(end.min.x + LINE_END_STUB, end.max.y)));
            }
        }
        out
    }
}
