//! One line, laid out ([`LineView`]): its galley and what hangs beside it, and the map between the
//! galley's chars and the source's columns.

use std::ops::Range;
use std::sync::Arc;

use egui::emath::GuiRounding;
use egui::epaint::text::PlacedRow;
use egui::text::CCursor;
use egui::{Galley, Pos2, Rect, Vec2};

use crate::project_notes::editor::model::LineKind;
use crate::project_notes::editor::model::inline::{self, Span};
use crate::project_notes::editor::view::sizes::*;
use crate::project_notes::editor::view::table::TableLine;
use crate::project_notes::editor::view::text::{Seat, end_x};

/// One line, laid out. Positions are in the column's own coordinates: x from its left edge,
/// y from the top of the content.
pub struct LineView {
    pub kind: LineKind,
    /// Its galley is its source: a line of an open code block or table, or a rule that shows it.
    pub raw: bool,
    /// Takes no room (folded away).
    pub hidden: bool,
    /// Top of the text, and the height the line takes.
    pub top: f32,
    pub height: f32,
    /// Left of the text.
    pub x: f32,
    pub galley: Option<Arc<Galley>>,
    /// The cells of a table's line; it has no galley of its own then. `None` while it is raw.
    pub table: Option<TableLine>,
    /// The line's source marker, only while it is shown: it ends where the text starts.
    pub lead: Option<Arc<Galley>>,
    /// The marker gives its place to the fold arrow while that shows: the margin has no room for
    /// both, the caret isn't in the marker, and there is text after it.
    pub lead_yields: bool,
    /// How deep in its list the line is: 0 for the outermost, and for other lines.
    pub level: usize,
    /// How far in each level is.
    pub(super) step: f32,
    /// Space above and below a list line.
    pub space: f32,
    /// `None`: nothing to fold; else whether it is folded.
    pub fold: Option<bool>,
    /// The `…` after a folded line's text.
    pub(super) dots: Option<Arc<Galley>>,
    /// The pieces of what follows the marker, as shown: a piece's text is its source where
    /// the caret shows its syntax.
    pub spans: Vec<Span>,
    /// Chars of the source's marker (not in the galley, unless raw).
    pub marker: usize,
    /// Chars in the source line.
    pub len: usize,
    /// Galley char ranges of inline code, to put a background behind.
    pub codes: Vec<Range<usize>>,
    /// Galley char ranges of links, to underline.
    pub links: Vec<Range<usize>>,
    /// The height of the first row.
    pub pitch: f32,
    /// Where the letters are in the rows. A marker's middle is the first row's.
    pub seat: Seat,
    /// The zoom it was laid out at.
    pub zoom: f32,
}

impl LineView {
    /// Shown chars are source chars: a raw line, or code (never parsed, nothing hidden).
    fn one_to_one(&self) -> bool {
        self.raw || self.kind.is_code_block()
    }

    pub(super) fn idx_to_col(&self, idx: usize) -> usize {
        if self.one_to_one() { idx.min(self.len) } else { (self.marker + inline::source_col(&self.spans, idx)).min(self.len) }
    }

    pub(super) fn col_to_idx(&self, col: usize) -> usize {
        if self.one_to_one() { col } else { inline::shown_col(&self.spans, col.saturating_sub(self.marker)) }
    }

    /// Where a shown marker starts, left of the text.
    pub(super) fn lead_left(&self) -> Option<f32> {
        self.lead.as_ref().map(|g| self.x - end_x(g))
    }

    /// The x of column `col` of the marker, while it is shown.
    pub(super) fn lead_x(&self, col: usize) -> Option<f32> {
        self.lead.as_ref().zip(self.lead_left()).map(|(g, left)| left + g.pos_from_cursor(CCursor::new(col)).min.x)
    }

    /// Where its galley is drawn, with the column's top left at `origin`: on a whole pixel. What is
    /// to be level with the text starts from here; rounded by itself, it could go the other way.
    pub fn text_at(&self, origin: Pos2, ppp: f32) -> Pos2 {
        Pos2::new(origin.x + self.x, (origin.y + self.top).round_to_pixels(ppp) + self.seat.drop)
    }

    /// The checkbox of a task line that draws one.
    pub fn checkbox(&self) -> Option<Rect> {
        (matches!(self.kind, LineKind::Task { .. }) && !self.hidden && self.lead.is_none()).then(|| {
            Rect::from_min_size(
                Pos2::new(TASK_PAD * self.zoom + self.step * self.level as f32, self.top + self.seat.middle - BOX * self.zoom / 2.0),
                Vec2::splat(BOX * self.zoom),
            )
        })
    }

    /// How far down from its top it draws: past its height for the header of a table shown row by
    /// row, whose cells are the first row's labels.
    pub fn reach(&self) -> f32 {
        let cells = self.table.iter().flat_map(|t| &t.cells);
        cells.map(|c| c.at.y + c.galley.size().y).fold(self.height, f32::max)
    }
}

/// The rows of `g` that chars `a..b` are on, each with which of its own chars those are.
fn rows_over(g: &Galley, a: usize, b: usize) -> Vec<(&PlacedRow, Range<usize>)> {
    let mut out = Vec::new();
    let mut start = 0;
    for r in &g.rows {
        let (s, e) = (a.max(start), b.min(start + r.glyphs.len()));
        if s < e {
            out.push((r, s - start..e - start));
        }
        start += r.char_count_including_newline();
    }
    out
}

/// Rects (relative to `g`) around the glyphs of its chars `a..b`, row by row: their font's box,
/// from its ascent to its descent.
pub(super) fn glyph_rects(g: &Galley, a: usize, b: usize) -> Vec<Rect> {
    let glyphs = |(r, chars): (&PlacedRow, Range<usize>)| {
        let first = &r.glyphs[chars.start];
        let top = r.min_y() + first.pos.y - first.font_impl_ascent;
        let x = |i: usize| r.pos.x + r.x_offset(i);
        Rect::from_min_max(Pos2::new(x(chars.start), top), Pos2::new(x(chars.end), top + first.font_impl_height))
    };
    rows_over(g, a, b).into_iter().map(glyphs).collect()
}

/// Where to underline chars `a..b` of `g`'s text (relative to `g`), one per row: from the left of
/// the first char to the right of the last, and the y of their baseline. egui's own underline
/// goes at the bottom of the row, which a note's tall lines put far below the letters.
pub(super) fn baselines(g: &Galley, a: usize, b: usize) -> Vec<(f32, f32, f32)> {
    let under = |(r, chars): (&PlacedRow, Range<usize>)| {
        let x = |i: usize| r.pos.x + r.x_offset(i);
        (x(chars.start), x(chars.end), r.min_y() + r.glyphs[chars.start].pos.y)
    };
    rows_over(g, a, b).into_iter().map(under).collect()
}

/// Rects (relative to `g`) over chars `a..b` of its text.
pub(super) fn idx_rects(g: &Galley, a: usize, b: usize) -> Vec<Rect> {
    let row = |(r, chars): (&PlacedRow, Range<usize>)| {
        let x = |i: usize| r.pos.x + r.x_offset(i);
        Rect::from_min_max(Pos2::new(x(chars.start), r.min_y()), Pos2::new(x(chars.end), r.max_y()))
    };
    rows_over(g, a, b).into_iter().map(row).collect()
}
