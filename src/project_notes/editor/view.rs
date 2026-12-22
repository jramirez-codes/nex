//! Laying out and painting the editor's lines. Each line becomes a galley in its look (a
//! rendered one with its syntax hidden, or the caret's block raw), stacked down one centred
//! column; the layout also answers where a char is, which char is at a point, and how the
//! caret moves by visual rows.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::{StrokeKind, TextShape};
use egui::text::{CCursor, LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::project_notes::editor::fold::Folds;
use crate::project_notes::editor::highlight::{Highlights, LineColors};
use crate::project_notes::editor::inline::{self, Span};
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::project_notes::editor::reveal::Reveal;
use crate::ui::icons;
use crate::ui::paint::bold;
use crate::ui::theme::Theme;

/// The column's widest, in points.
const MAX_COL: f32 = 680.0;
/// Space either side of the column, and in a pane narrower than [`NARROW`].
const SIDE: f32 = 28.0;
const SIDE_NARROW: f32 = 18.0;
const NARROW: f32 = 420.0;
/// Space above the first line (at zoom 1).
pub const TOP_PAD: f32 = 8.0;
/// Space below the last line, so it can scroll clear of the pane's edge (at zoom 1).
pub const BOTTOM_PAD: f32 = 48.0;

// Every size below is in points at zoom 1; `layout` multiplies each by the zoom.

/// The body's font size.
const BODY_FONT: f32 = 16.0;
/// A body line's height, as a multiple of the font.
const BODY_LINE: f32 = 1.5;
/// A heading's font size as a multiple of the body font, H1 to H6.
const HEADING_SCALE: [f32; 6] = [1.802, 1.602, 1.424, 1.266, 1.125, 1.0];
/// A heading's weight, H1 to H6 (the bold face is drawn for 600 and up).
const HEADING_WEIGHT: [u16; 6] = [700, 600, 600, 600, 600, 600];
/// The lightest weight drawn in the bold face.
const BOLD_FROM: u16 = 600;
/// A heading's line height, as a multiple of its own font size.
const HEADING_LINE: f32 = 1.2;
/// Space above a heading (but the note's first line), as a multiple of a body line.
const HEADING_ABOVE: f32 = 0.75;
/// Space below a heading, as a multiple of a body line.
const HEADING_BELOW: f32 = 0.25;
/// A list level's indent, and the room for a marker.
const LEVEL: f32 = 24.0;
/// A bullet's diameter, as a multiple of the body font.
const BULLET: f32 = 0.3;
/// An indent guide's width.
const GUIDE_WIDTH: f32 = 1.0;
/// An indent guide's opacity.
const GUIDE_ALPHA: f32 = 0.35;
/// A task's checkbox side.
const BOX: f32 = 15.0;
/// A checkbox's corner radius.
const BOX_RADIUS: f32 = 3.0;
/// An unchecked box's outline.
const BOX_STROKE: f32 = 1.3;
/// A struck-through line's (a checked task, `~~x~~`) stroke.
const STRIKE: f32 = 1.0;
/// Inline code and code blocks' font, as a multiple of the surrounding font.
const CODE_SCALE: f32 = 0.875;
/// Inline code's corner radius.
const INLINE_CODE_RADIUS: f32 = 4.0;
/// Inline code's padding left and right.
const INLINE_CODE_PAD: f32 = 2.0;
/// Inline code's background, as a white alpha.
const INLINE_CODE_ALPHA: u8 = 14;
/// Inline code's padding above and below its glyphs' box.
const INLINE_CODE_PAD_Y: f32 = 1.0;
/// A code block's side padding.
const CODE_PAD: f32 = 12.0;
/// A code block's top and bottom padding.
const CODE_PAD_Y: f32 = 8.0;
/// Space above and below a code block.
const CODE_GAP: f32 = 8.0;
/// A code block's corner radius.
const CODE_RADIUS: f32 = 4.0;
/// A code block's background, as a black alpha.
const CODE_ALPHA: u8 = 60;
/// The Copy button's side.
const COPY_SIZE: f32 = 22.0;
/// The Copy button's distance from the code block's top-right corner.
const COPY_INSET: f32 = 6.0;
/// The Copy button's alpha on a touch screen, where it is always shown.
pub const COPY_TOUCH_ALPHA: f32 = 0.45;
/// The Copy button's label once it has copied.
const COPIED_LABEL: &str = "Copied";
/// A blockquote's bar width.
const QUOTE_BAR: f32 = 2.0;
/// A blockquote's text indent, as a multiple of the body font.
const QUOTE_INDENT: f32 = 1.5;
/// A rule's thickness.
const RULE_WIDTH: f32 = 1.0;
/// A rule's opacity.
const RULE_ALPHA: f32 = 0.5;
/// Where an ordered list's number ends, before the text.
const NUMBER_GAP: f32 = 6.0;
/// The check mark's stroke.
const CHECK_STROKE: f32 = 1.6;

/// What [`layout`] depends on besides the text: when it is equal, the last layout stands.
#[derive(Clone, PartialEq)]
pub struct LayoutKey {
    pub edits: u64,
    pub reveal: Reveal,
    /// What is folded ([`Folds::rev`]).
    pub folds: u64,
    pub width: u32,
    pub ppp: u32,
    /// The theme's colours a layout bakes in: the text's, and the palette the code's
    /// syntax colours come from.
    pub colors: [Color32; 10],
    /// The zoom's bits (`f32::to_bits`).
    pub zoom: u32,
}

/// One line, laid out. Positions are in the column's own coordinates: x from its left edge,
/// y from the top of the content.
pub struct LineView {
    pub kind: LineKind,
    /// Shown as its source.
    pub raw: bool,
    /// Takes no room (a fence of a code block that isn't the caret's).
    pub hidden: bool,
    /// Top of the text, and the height the line takes.
    pub top: f32,
    pub height: f32,
    /// Left of the text.
    pub x: f32,
    pub galley: Option<Arc<Galley>>,
    /// A rendered line's spans, of what follows its marker.
    pub spans: Vec<Span>,
    /// Chars of the source's marker (hidden when rendered).
    pub marker: usize,
    /// Chars in the source line.
    pub len: usize,
    /// Galley char ranges of inline code, to put a background behind.
    pub codes: Vec<Range<usize>>,
    /// The height of the first row.
    pub pitch: f32,
    /// The zoom it was laid out at.
    pub zoom: f32,
}

/// All the lines, laid out.
pub struct Layout {
    pub lines: Vec<LineView>,
    /// The column's left edge in the pane.
    pub left: f32,
    /// Everything's height, with the room below.
    pub height: f32,
    /// The backgrounds of the code blocks.
    pub blocks: Vec<Rect>,
    /// The lines of each block's code (not its fences), by block: empty for a block with none.
    pub block_code: Vec<Range<usize>>,
    /// The zoom it was laid out at (1.0: the normal size); every size in it is scaled by it.
    pub zoom: f32,
    /// The column's width.
    pub width: f32,
}

/// Which lines' fold arrows are drawn besides the folded ones', which always are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Arrows {
    /// The line under the pointer.
    pub hover: Option<usize>,
    /// Every line's, faintly: a touch screen has no hover.
    pub touch: bool,
}

/// What a point is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// A task's checkbox (the line).
    Box(usize),
    /// The fold arrow of a line, or the dots after it when it is folded.
    Fold(usize),
    Text(Pos),
}

/// How a line is drawn: sizes already scaled by the zoom.
struct Look {
    size: f32,
    /// 400 for body text; headings carry [`HEADING_WEIGHT`].
    weight: u16,
    mono: bool,
    strike: bool,
    color: Color32,
    lh: f32,
    above: f32,
    below: f32,
    x: f32,
}

/// The weight a heading of level `n` (1 to 6) is drawn in.
#[cfg(test)]
pub fn heading_weight(n: usize) -> u16 {
    HEADING_WEIGHT[n - 1]
}

/// The look of a `kind` line at `zoom`; `first` is the note's first line, `raw` shows its syntax.
fn look(kind: LineKind, raw: bool, first: bool, t: &Theme, zoom: f32) -> Look {
    let body_lh = BODY_FONT * BODY_LINE * zoom;
    let para = Look { size: BODY_FONT * zoom, weight: 400, mono: false, strike: false, color: t.text, lh: body_lh, above: 0.0, below: 0.0, x: 0.0 };
    let list_x = |indent: usize| if raw { 0.0 } else { LEVEL * zoom * (indent / 2 + 1) as f32 };
    let code = BODY_FONT * CODE_SCALE * zoom;
    match kind {
        LineKind::Heading(n) => {
            let k = usize::from(n.clamp(1, 6)) - 1;
            let size = BODY_FONT * HEADING_SCALE[k] * zoom;
            Look {
                size,
                weight: HEADING_WEIGHT[k],
                lh: size * HEADING_LINE,
                above: if first { 0.0 } else { HEADING_ABOVE * body_lh },
                below: HEADING_BELOW * body_lh,
                ..para
            }
        }
        LineKind::Bullet { indent } | LineKind::Ordered { indent, .. } => Look { x: list_x(indent), ..para },
        LineKind::Task { indent, checked } => {
            Look { x: list_x(indent), color: if checked { t.text_dim } else { t.text }, strike: checked && !raw, ..para }
        }
        LineKind::Quote => Look { x: if raw { 0.0 } else { QUOTE_INDENT * BODY_FONT * zoom }, ..para },
        LineKind::Code => Look { size: code, mono: true, lh: code * BODY_LINE, x: CODE_PAD * zoom, ..para },
        LineKind::Fence => Look { size: code, mono: true, color: t.text_dim, lh: code * BODY_LINE, x: CODE_PAD * zoom, ..para },
        LineKind::Blank | LineKind::Paragraph | LineKind::Rule => para,
    }
}

fn font(l: &Look, bold_text: bool, code: bool) -> FontId {
    if l.mono {
        FontId::monospace(l.size)
    } else if code {
        FontId::monospace(l.size * CODE_SCALE)
    } else if bold_text || l.weight >= BOLD_FROM {
        bold(l.size)
    } else {
        FontId::proportional(l.size)
    }
}

fn format(l: &Look, font: FontId, color: Color32, italics: bool) -> TextFormat {
    TextFormat { font_id: font, color, italics, line_height: Some(l.lh), valign: Align::Center, ..TextFormat::default() }
}

struct Built {
    job: LayoutJob,
    spans: Vec<Span>,
    codes: Vec<Range<usize>>,
    marker: usize,
}

/// The job for one line: rendered, or raw with its syntax in the dim colour.
fn build(kind: LineKind, text: &str, raw: bool, l: &Look, t: &Theme, wrap: f32, colors: Option<&LineColors>) -> Built {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(wrap), ..LayoutJob::default() };
    job.break_on_newline = false;
    let chars: Vec<char> = text.chars().collect();
    let mut out = Built { job, spans: Vec::new(), codes: Vec::new(), marker: 0 };
    let slice = |a: usize, b: usize| -> String { chars[a..b].iter().collect() };
    if matches!(kind, LineKind::Code | LineKind::Fence) {
        if chars.is_empty() {
            return out;
        }
        // A code line in its syntax colours (char ranges), the rest in the code's colour.
        let plain = format(l, font(l, false, false), l.color, false);
        let mut at = 0;
        for (r, color) in colors.map(|c| c.as_slice()).unwrap_or_default() {
            let (start, end) = (r.start.min(chars.len()).max(at), r.end.min(chars.len()));
            if start >= end {
                continue;
            }
            if start > at {
                out.job.append(&slice(at, start), 0.0, plain.clone());
            }
            out.job.append(&slice(start, end), 0.0, TextFormat { color: *color, ..plain.clone() });
            at = end;
        }
        if at < chars.len() {
            out.job.append(&slice(at, chars.len()), 0.0, plain);
        }
        return out;
    }
    let marker = model::marker_len(text, kind).min(chars.len());
    out.marker = marker;
    let content = slice(marker, chars.len());
    let spans = inline::spans(&content);
    let dim = format(l, font(l, false, false), t.text_dim, false);
    let span_format = |s: &Span| {
        let color = if s.link { t.accent } else { l.color };
        let mut f = format(l, font(l, s.bold, s.code), color, s.italic);
        if s.link {
            f.underline = Stroke::new(1.0, t.accent);
        }
        if l.strike {
            f.strikethrough = Stroke::new(STRIKE, t.text_dim);
        } else if s.strike {
            f.strikethrough = Stroke::new(STRIKE, l.color);
        }
        f
    };
    if raw {
        if marker > 0 {
            out.job.append(&slice(0, marker), 0.0, dim.clone());
        }
        let mut at = 0;
        for s in &spans {
            if s.src.start > at {
                out.job.append(&slice(marker + at, marker + s.src.start), 0.0, dim.clone());
            }
            if s.code {
                out.codes.push(marker + s.src.start..marker + s.src.end);
            }
            out.job.append(&slice(marker + s.src.start, marker + s.src.end), 0.0, span_format(s));
            at = s.src.end;
        }
        let end = chars.len() - marker;
        if at < end {
            out.job.append(&slice(marker + at, chars.len()), 0.0, dim);
        }
    } else {
        let mut at = 0;
        for s in &spans {
            if s.code {
                out.codes.push(at..at + s.shown_len());
            }
            out.job.append(&s.text, 0.0, span_format(s));
            at += s.shown_len();
        }
    }
    out.spans = if raw { Vec::new() } else { spans };
    out
}

/// How far below a row's top `font` puts its baseline.
fn ascent(p: &Painter, font: FontId) -> f32 {
    p.layout_no_wrap("x".to_owned(), font, Color32::WHITE).rows[0].glyphs[0].font_impl_ascent
}

/// Move the glyphs of the char ranges `codes` (inline code) down by `drop`, onto the baseline
/// of the text around them. egui puts each font's baseline its own ascent below the row's top,
/// whatever `valign` says when the line heights are equal, so a smaller font sits high. The
/// rows themselves keep their heights.
fn lower(galley: &mut Arc<Galley>, codes: &[Range<usize>], drop: f32) {
    let galley = Arc::make_mut(galley);
    let mut start = 0;
    for placed in &mut galley.rows {
        let row = Arc::make_mut(&mut placed.row);
        let chars = row.glyphs.len();
        for (i, glyph) in row.glyphs.iter_mut().enumerate() {
            if !codes.iter().any(|r| r.contains(&(start + i))) {
                continue;
            }
            glyph.pos.y += drop;
            if !glyph.uv_rect.is_nothing() {
                let first = glyph.first_vertex as usize;
                for vertex in &mut row.visuals.mesh.vertices[first..first + 4] {
                    vertex.pos.y += drop;
                }
            }
        }
        start += chars;
    }
}

/// Lay out `lines` for a pane `pane_w` wide.
#[allow(clippy::too_many_arguments)]
pub fn layout(
    p: &Painter,
    lines: &[String],
    kinds: &[LineKind],
    reveal: &Reveal,
    folds: &Folds,
    t: &Theme,
    pane_w: f32,
    zoom: f32,
    hl: &mut Highlights,
) -> Layout {
    let raw = reveal.lines.clone();
    let _ = folds;
    let side = if pane_w < NARROW { SIDE_NARROW } else { SIDE };
    let width = (pane_w - 2.0 * side).clamp(40.0, MAX_COL * zoom);
    let left = ((pane_w - width) / 2.0).max(0.0);
    let mut views: Vec<LineView> = Vec::with_capacity(lines.len());
    let mut blocks = Vec::new();
    let mut block_code = Vec::new();
    let mut y = TOP_PAD * zoom;
    let mut below = 0.0;
    let mut i = 0;
    while i < lines.len() {
        if kinds[i].is_code_block() {
            let span = model::block(kinds, i);
            let open = raw.contains(&i);
            let has_code = kinds[span.clone()].contains(&LineKind::Code);
            // The block's syntax colours, by the language after its opening fence.
            let code: Vec<usize> = span.clone().filter(|&n| kinds[n] == LineKind::Code).collect();
            let lang = lines[span.start].trim_start().trim_start_matches(['`', '~']).split_whitespace().next().unwrap_or("");
            let code_text: Vec<String> = code.iter().map(|&n| lines[n].clone()).collect();
            let colors = hl.colors(p.ctx(), lang, &code_text, t);
            y += below + CODE_GAP * zoom;
            let block_top = y;
            y += CODE_PAD_Y * zoom;
            let mut first_shown = true;
            for n in span.clone() {
                let hidden = kinds[n] == LineKind::Fence && !open;
                let l = look(kinds[n], open, false, t, zoom);
                let mut v = LineView {
                    kind: kinds[n],
                    raw: open,
                    hidden,
                    top: y,
                    height: 0.0,
                    x: l.x,
                    galley: None,
                    spans: Vec::new(),
                    marker: 0,
                    len: lines[n].chars().count(),
                    codes: Vec::new(),
                    pitch: l.lh,
                    zoom,
                };
                if !hidden {
                    let line_colors = colors.as_ref().and_then(|c| code.binary_search(&n).ok().and_then(|k| c.get(k)));
                    // The first row clears the Copy button in the block's corner.
                    let room =
                        if std::mem::take(&mut first_shown) && has_code { (COPY_SIZE + 2.0 * COPY_INSET - CODE_PAD + 4.0) * zoom } else { 0.0 };
                    let b = build(kinds[n], &lines[n], open, &l, t, width - 2.0 * CODE_PAD * zoom - room, line_colors);
                    v.height = l.lh;
                    if !b.job.is_empty() {
                        let g = p.layout_job(b.job);
                        v.height = g.size().y.max(l.lh);
                        v.galley = Some(g);
                    }
                } else if !has_code && n == span.start {
                    // An empty block: its opening fence stands in as the row to click.
                    v.hidden = false;
                    v.height = l.lh;
                }
                y += v.height;
                views.push(v);
            }
            y += CODE_PAD_Y * zoom;
            blocks.push(Rect::from_min_max(Pos2::new(0.0, block_top), Pos2::new(width, y)));
            block_code.push(code.first().map_or(span.start..span.start, |&a| a..code[code.len() - 1] + 1));
            below = CODE_GAP * zoom;
            i = span.end;
            continue;
        }
        let is_raw = raw.contains(&i);
        let l = look(kinds[i], is_raw, i == 0, t, zoom);
        let b = build(kinds[i], &lines[i], is_raw, &l, t, (width - l.x).max(20.0), None);
        y += below + l.above;
        let mut v = LineView {
            kind: kinds[i],
            raw: is_raw,
            hidden: false,
            top: y,
            height: l.lh,
            x: l.x,
            galley: None,
            spans: b.spans,
            marker: b.marker,
            len: lines[i].chars().count(),
            codes: b.codes,
            pitch: l.lh,
            zoom,
        };
        if !b.job.is_empty() {
            let mut g = p.layout_job(b.job);
            if !v.codes.is_empty() {
                let drop = ascent(p, font(&l, false, false)) - ascent(p, font(&l, false, true));
                lower(&mut g, &v.codes, drop);
            }
            v.height = g.size().y.max(l.lh);
            v.galley = Some(g);
        }
        y += v.height;
        below = l.below;
        views.push(v);
        i += 1;
    }
    hl.end_layout();
    Layout { lines: views, left, height: y + below + BOTTOM_PAD * zoom, blocks, block_code, zoom, width }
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

impl LineView {
    /// Shown chars are source chars: a raw line, or code (never parsed, nothing hidden).
    fn one_to_one(&self) -> bool {
        self.raw || self.kind.is_code_block()
    }

    fn idx_to_col(&self, idx: usize) -> usize {
        if self.one_to_one() { idx.min(self.len) } else { (self.marker + inline::source_col(&self.spans, idx)).min(self.len) }
    }

    fn col_to_idx(&self, col: usize) -> usize {
        if self.one_to_one() { col } else { inline::shown_col(&self.spans, col.saturating_sub(self.marker)) }
    }

    /// The checkbox of a rendered task line.
    pub fn checkbox(&self) -> Option<Rect> {
        (matches!(self.kind, LineKind::Task { .. }) && !self.raw).then(|| {
            Rect::from_min_size(
                Pos2::new(self.x - (LEVEL + BOX) / 2.0 * self.zoom, self.top + (self.pitch - BOX * self.zoom) / 2.0),
                Vec2::splat(BOX * self.zoom),
            )
        })
    }

    /// Rects (relative to the galley) around the glyphs of chars `a..b`, row by row: their
    /// font's box, from its ascent to its descent.
    fn glyph_rects(&self, a: usize, b: usize) -> Vec<Rect> {
        let Some(g) = &self.galley else { return Vec::new() };
        let mut out = Vec::new();
        let mut start = 0;
        for r in &g.rows {
            let n = r.glyphs.len();
            let (s, e) = (a.max(start), b.min(start + n));
            if s < e {
                let first = &r.glyphs[s - start];
                let top = r.min_y() + first.pos.y - first.font_impl_ascent;
                let (x0, x1) = (r.x_offset(s - start), r.x_offset(e - start));
                out.push(Rect::from_min_max(Pos2::new(x0, top), Pos2::new(x1, top + first.font_impl_height)));
            }
            start += r.char_count_including_newline();
        }
        out
    }

    /// Rects (relative to the galley) over chars `a..b` of the galley's text.
    fn idx_rects(&self, a: usize, b: usize) -> Vec<Rect> {
        let Some(g) = &self.galley else { return Vec::new() };
        let mut out = Vec::new();
        let mut start = 0;
        for r in &g.rows {
            let n = r.glyphs.len();
            let (s, e) = (a.max(start), b.min(start + n));
            if s < e {
                let (x0, x1) = (r.x_offset(s - start), r.x_offset(e - start));
                out.push(Rect::from_min_max(Pos2::new(x0, r.min_y()), Pos2::new(x1, r.max_y())));
            }
            start += r.char_count_including_newline();
        }
        out
    }
}

impl Layout {
    /// The nearest line that takes room, to a point at `y`.
    fn line_near(&self, y: f32) -> Option<usize> {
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

    /// The column in `line` at the point `pos` (column coordinates).
    pub fn col_at(&self, line: usize, pos: Vec2) -> usize {
        let v = &self.lines[line];
        match &v.galley {
            Some(g) => v.idx_to_col(g.cursor_from_pos(pos - Vec2::new(v.x, v.top)).index),
            None => v.marker.min(v.len),
        }
    }

    /// What `pos` (column coordinates) is on.
    pub fn hit(&self, pos: Vec2) -> Option<Hit> {
        let at = pos.to_pos2();
        for (i, v) in self.lines.iter().enumerate() {
            if v.checkbox().is_some_and(|r| r.expand(3.0).contains(at)) {
                return Some(Hit::Box(i));
            }
        }
        let line = self.line_near(pos.y)?;
        Some(Hit::Text(Pos::new(line, self.col_at(line, pos))))
    }

    /// Code block `block`'s Copy button, in column coordinates: inset from the block's top-right
    /// corner, inside its padding.
    pub fn copy_button(&self, block: usize) -> Rect {
        let b = self.blocks[block];
        let (side, inset) = (COPY_SIZE * self.zoom, COPY_INSET * self.zoom);
        Rect::from_min_size(Pos2::new(b.right() - inset - side, b.top() + inset), Vec2::splat(side))
    }

    /// Whether `r` (column coordinates) is over a row of text in code block `block`.
    fn covers_text(&self, block: usize, r: Rect) -> bool {
        let span = self.blocks[block].y_range();
        self.lines
            .iter()
            .filter(|v| !v.hidden && span.contains(v.top))
            .any(|v| v.galley.as_ref().is_some_and(|g| g.rows.iter().any(|row| row.rect().translate(Vec2::new(v.x, v.top)).intersects(r))))
    }

    /// The caret's bar at `col` of `line`.
    pub fn caret_rect(&self, line: usize, col: usize) -> Rect {
        let v = &self.lines[line.min(self.lines.len() - 1)];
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
    /// in y: for entering a line from above or below.
    fn edge_y(&self, line: usize, last: bool) -> f32 {
        let v = &self.lines[line];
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
        let at = Vec2::new(x, self.edge_y(next, dir < 0));
        Some(Pos::new(next, self.col_at(next, at)))
    }

    /// The char nearest `x` (column coordinates) at content height `y`.
    pub fn at(&self, x: f32, y: f32) -> Option<Pos> {
        let line = self.line_near(y)?;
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
            let mut rects: Vec<Rect> = v.idx_rects(v.col_to_idx(from), v.col_to_idx(to)).into_iter().map(|r| r.translate(off)).collect();
            if goes_on {
                let end = self.caret_rect(line, v.len);
                rects.push(Rect::from_min_max(end.min, Pos2::new(end.min.x + 5.0, end.max.y)));
            }
            out.extend(rects);
        }
        out
    }
}

/// Paint the layout: `origin` is where the column's top-left is on screen; `clip` the pane.
pub fn paint(p: &Painter, lay: &Layout, origin: Pos2, t: &Theme, selection: Option<(Pos, Pos)>, caret: Option<Pos>, arrows: Arrows) {
    let _ = arrows;
    let clip = p.clip_rect();
    let shown = |top: f32, h: f32| origin.y + top + h >= clip.top() - 2.0 && origin.y + top <= clip.bottom() + 2.0;
    let at = |r: Rect| r.translate(origin.to_vec2());
    for b in &lay.blocks {
        if shown(b.top(), b.height()) {
            p.rect_filled(at(*b), CODE_RADIUS * lay.zoom, Color32::from_black_alpha(CODE_ALPHA));
        }
    }
    let selected = selection.map_or_else(Vec::new, |(a, b)| lay.selection_rects(a, b));
    if !selected.is_empty() {
        for &r in &selected {
            if shown(r.top(), r.height()) {
                // The terminal's selection colour, so a selection looks the same in every pane.
                p.rect_filled(at(r), 0.0, t.selection);
            }
        }
    }
    for v in lay.lines.iter().filter(|v| !v.hidden && shown(v.top, v.height)) {
        let text_at = origin + Vec2::new(v.x, v.top);
        paint_guides(p, v, origin, t);
        for r in &v.codes {
            for rect in v.glyph_rects(r.start, r.end) {
                let rect = rect.translate(text_at.to_vec2()).expand2(Vec2::new(INLINE_CODE_PAD, INLINE_CODE_PAD_Y) * v.zoom);
                p.rect_filled(rect, INLINE_CODE_RADIUS * v.zoom, Color32::from_white_alpha(INLINE_CODE_ALPHA));
            }
        }
        if let Some(g) = &v.galley {
            p.galley(text_at, g.clone(), t.text);
            // The selected chars again, in the config's `selection-foreground`.
            if let Some(color) = t.selection_text {
                let line = Rect::from_min_size(text_at, g.size());
                for r in selected.iter().map(|&r| at(r)).filter(|r| r.intersects(line)) {
                    let text = TextShape::new(text_at, g.clone(), color).with_override_text_color(color);
                    p.with_clip_rect(r.intersect(clip)).add(text);
                }
            }
        }
        if !v.raw {
            paint_marker(p, v, origin, t, lay.width);
        }
    }
    if let Some(c) = caret {
        let r = at(lay.caret_rect(c.line, c.col));
        p.rect_filled(Rect::from_min_max(Pos2::new(r.min.x - 0.75, r.min.y), Pos2::new(r.min.x + 0.75, r.max.y)), 0.0, t.accent);
    }
}

/// How a code block's Copy button is drawn.
#[derive(Clone, Copy)]
pub struct ButtonLook {
    /// How opaque it is: 1.0, or [`COPY_TOUCH_ALPHA`] on a touch screen.
    pub alpha: f32,
    /// The pointer is on it.
    pub hot: bool,
    /// It has just copied: a check, and "Copied" where there is room.
    pub copied: bool,
}

/// Paint block `block`'s Copy button, `origin` being the column's top-left on screen.
pub fn paint_copy_button(p: &Painter, lay: &Layout, origin: Pos2, t: &Theme, block: usize, look: ButtonLook) {
    let z = lay.zoom;
    let mut r = lay.copy_button(block).translate(origin.to_vec2());
    let tint = |c: Color32| c.gamma_multiply(look.alpha);
    let label = look.copied.then(|| p.layout_no_wrap(COPIED_LABEL.to_owned(), FontId::proportional(BODY_FONT * 0.75 * z), tint(t.text_dim)));
    let icon = r;
    // The label only where it covers no text (a long first line leaves no room for it).
    let label = label.filter(|g| !lay.covers_text(block, lay.copy_button(block).with_min_x(lay.copy_button(block).left() - g.size().x - 6.0 * z)));
    if let Some(g) = &label {
        r.min.x -= g.size().x + 6.0 * z;
    }
    p.rect_filled(r, 4.0 * z, tint(Color32::from_white_alpha(if look.hot { 40 } else { 20 })));
    if let Some(g) = label {
        p.galley(Pos2::new(r.left() + 6.0 * z, r.center().y - g.size().y / 2.0), g, t.text_dim);
    }
    let glyph = icon.shrink(4.0 * z);
    let color = tint(if look.hot || look.copied { t.text } else { t.text_dim });
    if look.copied {
        icons::icon_tick(p, glyph, color);
    } else {
        icons::icon_copy(p, glyph, color);
    }
}

/// A nested list line's indent guides: for each ancestor level, a thin line at that level's
/// marker centre down the line's full height (consecutive lines join into one guide). None on
/// a raw line: its source starts at the column's edge, where the guides would cross it.
fn paint_guides(p: &Painter, v: &LineView, origin: Pos2, t: &Theme) {
    let (LineKind::Bullet { indent } | LineKind::Ordered { indent, .. } | LineKind::Task { indent, .. }) = v.kind else { return };
    if v.raw {
        return;
    }
    let color = t.text_dim.gamma_multiply(GUIDE_ALPHA);
    for level in 1..=indent / 2 {
        let cx = origin.x + LEVEL * v.zoom * (level as f32 - 0.5);
        let bar = Rect::from_center_size(Pos2::new(cx, origin.y + v.top + v.height / 2.0), Vec2::new(GUIDE_WIDTH * v.zoom, v.height));
        p.rect_filled(bar, 0.0, color);
    }
}

/// What stands where a rendered line's marker was: a dot, a number, a box, a bar, a rule.
/// `width` is the column's.
fn paint_marker(p: &Painter, v: &LineView, origin: Pos2, t: &Theme, width: f32) {
    let z = v.zoom;
    let cy = origin.y + v.top + v.pitch / 2.0;
    match v.kind {
        LineKind::Bullet { .. } => {
            p.circle_filled(Pos2::new(origin.x + v.x - LEVEL * z / 2.0, cy), BULLET * BODY_FONT * z / 2.0, t.text_dim);
        }
        LineKind::Ordered { n, .. } => {
            let g = p.layout_no_wrap(format!("{n}."), FontId::proportional(BODY_FONT * z), t.text_dim);
            p.galley(Pos2::new(origin.x + v.x - NUMBER_GAP * z - g.size().x, cy - g.size().y / 2.0), g, t.text_dim);
        }
        LineKind::Task { checked, .. } => {
            let Some(r) = v.checkbox() else { return };
            let r = r.translate(origin.to_vec2());
            if checked {
                p.rect_filled(r, BOX_RADIUS * z, t.accent);
                let c = r.center();
                let stroke = Stroke::new(CHECK_STROKE * z, Color32::WHITE);
                p.line_segment([c + Vec2::new(-3.5, 0.2) * z, c + Vec2::new(-1.0, 3.0) * z], stroke);
                p.line_segment([c + Vec2::new(-1.0, 3.0) * z, c + Vec2::new(4.0, -3.0) * z], stroke);
            } else {
                p.rect_stroke(r, CornerRadius::same((BOX_RADIUS * z).round() as u8), Stroke::new(BOX_STROKE * z, t.text_dim), StrokeKind::Inside);
            }
        }
        LineKind::Quote => {
            let bar = Rect::from_min_size(Pos2::new(origin.x, origin.y + v.top), Vec2::new(QUOTE_BAR * z, v.height));
            p.rect_filled(bar, 0.0, t.accent);
        }
        LineKind::Rule => {
            let line = Rect::from_center_size(Pos2::new(origin.x + width / 2.0, cy), Vec2::new(width, RULE_WIDTH * z));
            p.rect_filled(line, 0.0, t.text_dim.gamma_multiply(RULE_ALPHA));
        }
        _ => {}
    }
}
