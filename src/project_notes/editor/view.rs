//! Laying out and painting the editor's lines. Each line becomes a galley in its look (a
//! rendered one with its syntax hidden, or the caret's block raw), stacked down one centred
//! column; the layout also answers where a char is, which char is at a point, and how the
//! caret moves by visual rows.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::StrokeKind;
use egui::text::{CCursor, LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::project_notes::editor::highlight::{Highlights, LineColors};
use crate::project_notes::editor::inline::{self, Span};
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::ui::paint::bold;
use crate::ui::theme::Theme;

/// The column's widest, in points.
const MAX_COL: f32 = 680.0;
/// Space either side of the column, and in a pane narrower than [`NARROW`].
const SIDE: f32 = 28.0;
const SIDE_NARROW: f32 = 18.0;
const NARROW: f32 = 420.0;
/// Space above the first line.
pub const TOP_PAD: f32 = 8.0;
/// Space below the last line, so it can scroll clear of the pane's edge.
pub const BOTTOM_PAD: f32 = 48.0;
const TEXT: f32 = 14.5;
const CODE: f32 = 13.0;
/// A list level's indent, and the room for a marker.
const LEVEL: f32 = 22.0;
const BOX: f32 = 15.0;
const CODE_PAD: f32 = 12.0;
const QUOTE_INDENT: f32 = 14.0;

/// What [`layout`] depends on besides the text: when it is equal, the last layout stands.
#[derive(Clone, Copy, PartialEq)]
pub struct LayoutKey {
    pub edits: u64,
    pub raw: (usize, usize),
    pub width: u32,
    pub ppp: u32,
    pub colors: [Color32; 4],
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
    /// The zoom it was laid out at (1.0: the normal size); every size in it is scaled by it.
    pub zoom: f32,
}

/// What a point is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// A task's checkbox (the line).
    Box(usize),
    Text(Pos),
}

struct Look {
    size: f32,
    bold: bool,
    italic: bool,
    mono: bool,
    upper: bool,
    strike: bool,
    spacing: f32,
    color: Color32,
    lh: f32,
    above: f32,
    below: f32,
    x: f32,
}

fn look(kind: LineKind, raw: bool, first: bool, t: &Theme) -> Look {
    let para = Look {
        size: TEXT,
        bold: false,
        italic: false,
        mono: false,
        upper: false,
        strike: false,
        spacing: 0.0,
        color: t.text,
        lh: TEXT * 1.55,
        above: 0.0,
        below: 0.0,
        x: 0.0,
    };
    let list_x = |indent: usize| if raw { 0.0 } else { LEVEL * (indent / 2 + 1) as f32 };
    match kind {
        LineKind::Heading(1) => {
            Look { size: 26.0, bold: true, color: t.text_bright, lh: 26.0 * 1.3, above: if first { 0.0 } else { 14.0 }, below: 8.0, ..para }
        }
        LineKind::Heading(2) => {
            Look { size: 12.5, bold: true, upper: !raw, spacing: 1.2, color: t.text_dim, lh: 12.5 * 1.6, above: 18.0, below: 6.0, ..para }
        }
        LineKind::Heading(_) => Look { size: 15.5, bold: true, color: t.text_bright, lh: 15.5 * 1.4, above: 12.0, below: 4.0, ..para },
        LineKind::Blank => Look { lh: para.lh / 2.0, ..para },
        LineKind::Bullet { indent } | LineKind::Ordered { indent, .. } => Look { x: list_x(indent), ..para },
        LineKind::Task { indent, checked } => {
            Look { x: list_x(indent), color: if checked { t.text_dim } else { t.text }, strike: checked && !raw, ..para }
        }
        LineKind::Quote => Look { italic: true, color: t.text_dim, x: if raw { 0.0 } else { QUOTE_INDENT }, ..para },
        LineKind::Code => Look { size: CODE, mono: true, lh: CODE * 1.55, x: CODE_PAD, ..para },
        LineKind::Fence => Look { size: CODE, mono: true, color: t.text_dim, lh: CODE * 1.55, x: CODE_PAD, ..para },
        LineKind::Paragraph => para,
    }
}

fn font(l: &Look, bold_text: bool, code: bool) -> FontId {
    if l.mono {
        FontId::monospace(l.size)
    } else if code {
        FontId::monospace(l.size * 0.9)
    } else if bold_text || l.bold {
        bold(l.size)
    } else {
        FontId::proportional(l.size)
    }
}

fn format(l: &Look, font: FontId, color: Color32, italics: bool) -> TextFormat {
    TextFormat {
        font_id: font,
        color,
        italics,
        extra_letter_spacing: l.spacing,
        line_height: Some(l.lh),
        valign: Align::Center,
        ..TextFormat::default()
    }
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
        let mut f = format(l, font(l, s.bold, s.code), color, l.italic || s.italic);
        if s.link {
            f.underline = Stroke::new(1.0, t.accent);
        }
        if l.strike {
            f.strikethrough = Stroke::new(1.0, t.text_dim);
        }
        f
    };
    let shown = |s: &Span| -> String { if l.upper { s.text.chars().map(single_upper).collect() } else { s.text.clone() } };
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
            out.job.append(&s.text, 0.0, span_format(s));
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
                out.codes.push(at..at + s.src.len());
            }
            out.job.append(&shown(s), 0.0, span_format(s));
            at += s.src.len();
        }
    }
    out.spans = if raw { Vec::new() } else { spans };
    out
}

/// `c` in capitals, when that is still one char (so the shown text keeps its length).
fn single_upper(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// Lay out `lines` for a pane `pane_w` wide.
#[allow(clippy::too_many_arguments)]
pub fn layout(
    p: &Painter,
    lines: &[String],
    kinds: &[LineKind],
    raw: Range<usize>,
    t: &Theme,
    pane_w: f32,
    zoom: f32,
    hl: &mut Highlights,
) -> Layout {
    let side = if pane_w < NARROW { SIDE_NARROW } else { SIDE };
    let width = (pane_w - 2.0 * side).clamp(40.0, MAX_COL * zoom);
    let left = ((pane_w - width) / 2.0).max(0.0);
    let mut views: Vec<LineView> = Vec::with_capacity(lines.len());
    let mut blocks = Vec::new();
    let mut y = TOP_PAD;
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
            let colors = hl.colors(lang, &code_text, t);
            y += below + 8.0;
            let block_top = y;
            y += CODE_PAD;
            for n in span.clone() {
                let hidden = kinds[n] == LineKind::Fence && !open;
                let l = zoomed(look(kinds[n], open, false, t), zoom);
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
                };
                if !hidden {
                    let line_colors = colors.as_ref().and_then(|c| code.iter().position(|&m| m == n).and_then(|k| c.get(k)));
                    let b = build(kinds[n], &lines[n], open, &l, t, width - 2.0 * CODE_PAD, line_colors);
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
            y += CODE_PAD;
            blocks.push(Rect::from_min_max(Pos2::new(0.0, block_top), Pos2::new(width, y)));
            below = 8.0;
            i = span.end;
            continue;
        }
        let is_raw = raw.contains(&i);
        let l = zoomed(look(kinds[i], is_raw, i == 0, t), zoom);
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
        };
        if !b.job.is_empty() {
            let g = p.layout_job(b.job);
            v.height = g.size().y.max(l.lh);
            v.galley = Some(g);
        }
        y += v.height;
        below = l.below;
        views.push(v);
        i += 1;
    }
    hl.end_layout();
    Layout { lines: views, left, height: y + below + BOTTOM_PAD, blocks, zoom }
}

/// `l` at zoom `zoom`: its sizes, spacing and indent scaled.
fn zoomed(l: Look, zoom: f32) -> Look {
    Look { size: l.size * zoom, spacing: l.spacing * zoom, lh: l.lh * zoom, above: l.above * zoom, below: l.below * zoom, x: l.x * zoom, ..l }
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
        (matches!(self.kind, LineKind::Task { .. }) && !self.raw)
            .then(|| Rect::from_min_size(Pos2::new(self.x - LEVEL + 2.0, self.top + (self.pitch - BOX) / 2.0), Vec2::splat(BOX)))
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

    /// The caret's bar at `col` of `line`.
    pub fn caret_rect(&self, line: usize, col: usize) -> Rect {
        let v = &self.lines[line.min(self.lines.len() - 1)];
        match &v.galley {
            Some(g) => {
                let r = g.pos_from_cursor(CCursor { index: v.col_to_idx(col), prefer_next_row: true });
                Rect::from_min_max(Pos2::new(v.x + r.min.x, v.top + r.min.y), Pos2::new(v.x + r.min.x, v.top + r.max.y))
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
pub fn paint(p: &Painter, lay: &Layout, origin: Pos2, t: &Theme, selection: Option<(Pos, Pos)>, caret: Option<Pos>) {
    let clip = p.clip_rect();
    let shown = |top: f32, h: f32| origin.y + top + h >= clip.top() - 2.0 && origin.y + top <= clip.bottom() + 2.0;
    let at = |r: Rect| r.translate(origin.to_vec2());
    for b in &lay.blocks {
        if shown(b.top(), b.height()) {
            p.rect_filled(at(*b), 6.0, Color32::from_black_alpha(60));
        }
    }
    if let Some((a, b)) = selection {
        for r in lay.selection_rects(a, b) {
            if shown(r.top(), r.height()) {
                p.rect_filled(at(r), 0.0, t.accent.gamma_multiply(60.0 / 255.0));
            }
        }
    }
    for v in lay.lines.iter().filter(|v| !v.hidden && shown(v.top, v.height)) {
        let text_at = origin + Vec2::new(v.x, v.top);
        for r in &v.codes {
            for rect in v.idx_rects(r.start, r.end) {
                let rect = rect.translate(text_at.to_vec2()).expand2(Vec2::new(2.0, -1.0));
                p.rect_filled(rect, 3.0, Color32::from_white_alpha(14));
            }
        }
        if let Some(g) = &v.galley {
            p.galley(text_at, g.clone(), t.text);
        }
        if !v.raw {
            paint_marker(p, v, origin, t, lay.zoom);
        }
    }
    if let Some(c) = caret {
        let r = at(lay.caret_rect(c.line, c.col));
        p.rect_filled(Rect::from_min_max(Pos2::new(r.min.x - 0.75, r.min.y), Pos2::new(r.min.x + 0.75, r.max.y)), 0.0, t.accent);
    }
}

/// What stands where a rendered line's marker was: a dot, a number, a box, a bar.
fn paint_marker(p: &Painter, v: &LineView, origin: Pos2, t: &Theme, zoom: f32) {
    let cy = origin.y + v.top + v.pitch / 2.0;
    match v.kind {
        LineKind::Bullet { .. } => {
            p.circle_filled(Pos2::new(origin.x + v.x - LEVEL + 8.0, cy), 2.25, t.text_dim);
        }
        LineKind::Ordered { n, .. } => {
            let g = p.layout_no_wrap(format!("{n}."), FontId::proportional(TEXT * zoom), t.text_dim);
            p.galley(Pos2::new(origin.x + v.x - 6.0 - g.size().x, cy - g.size().y / 2.0), g, t.text_dim);
        }
        LineKind::Task { checked, .. } => {
            let Some(r) = v.checkbox() else { return };
            let r = r.translate(origin.to_vec2());
            if checked {
                p.rect_filled(r, 3.0, t.text);
                let c = r.center();
                let stroke = Stroke::new(1.6, t.window);
                p.line_segment([c + Vec2::new(-3.5, 0.2), c + Vec2::new(-1.0, 3.0)], stroke);
                p.line_segment([c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.0, -3.0)], stroke);
            } else {
                p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.3, t.text_dim), StrokeKind::Inside);
            }
        }
        LineKind::Quote => {
            let bar = Rect::from_min_size(Pos2::new(origin.x, origin.y + v.top), Vec2::new(3.0, v.height));
            p.rect_filled(bar, 1.5, t.text_dim);
        }
        _ => {}
    }
}
