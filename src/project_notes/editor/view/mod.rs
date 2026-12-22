//! Laying out and painting the editor's lines, with the sizes of Obsidian's live preview.
//! Each line's text becomes a galley in its look, its syntax hidden but where the caret shows
//! it (an open code block and a rule's source are shown raw), stacked down one centred column.
//! A shown marker hangs left of the text, so showing syntax never moves where text starts.
//! The layout also answers where a char is, which char is at a point, and how the caret moves
//! by visual rows.

pub mod copy_button;
pub mod highlight;

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::{StrokeKind, TextShape};
use egui::text::{CCursor, LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Stroke, Vec2};

use crate::project_notes::editor::model::fold::{self, Folds};
use crate::project_notes::editor::model::inline::{self, Span};
use crate::project_notes::editor::model::reveal::Reveal;
use crate::project_notes::editor::model::{self, LineKind, Pos};
use crate::project_notes::editor::view::highlight::{Highlights, LineColors};
use crate::ui::icons;
use crate::ui::paint::bold;
use crate::ui::theme::Theme;

/// The column's widest, in points.
const MAX_COL: f32 = 700.0;
/// Space either side of the column, and in a pane narrower than [`NARROW`].
const SIDE: f32 = 32.0;
const SIDE_NARROW: f32 = 24.0;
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
const HEADING_SCALE: [f32; 6] = [1.618, 1.462, 1.318, 1.188, 1.076, 1.0];
/// A heading's weight, H1 to H6 (the bold face is drawn for 600 and up).
const HEADING_WEIGHT: [u16; 6] = [700, 600, 600, 600, 600, 600];
/// The lightest weight drawn in the bold face.
const BOLD_FROM: u16 = 600;
/// A heading's line height, as a multiple of its own font size, H1 to H6.
const HEADING_LINE: [f32; 6] = [1.2, 1.2, 1.3, 1.4, 1.5, 1.5];
/// Space above a heading (but the note's first line, and one a blank line after another
/// heading).
const HEADING_ABOVE: f32 = 16.0;
/// A list level's indent, where there is room for it.
const LEVEL: f32 = 36.0;
/// What a list leaves for the text of its deepest item: this many of the body's font size, but no
/// more than this share of the column.
const TEXT_ROOM: (f32, f32) = (5.0, 0.4);
/// A list line's padding before its marker.
const LIST_PAD: f32 = 12.0;
/// Space above and below each list line.
const LIST_SPACE: f32 = 1.2;
/// A bullet's diameter, as a multiple of the body font.
const BULLET: f32 = 0.3;
/// How much wider in radius a folded item's halo is than its bullet, and its opacity.
const HALO: f32 = 4.0;
const HALO_ALPHA: f32 = 0.1;
/// An indent guide's width.
const GUIDE_WIDTH: f32 = 1.0;
/// Where an indent guide is, from its level's left edge.
const GUIDE_X: f32 = 13.6;
/// An indent guide's opacity, of the text's colour.
const GUIDE_ALPHA: f32 = 0.12;
/// A task's checkbox side.
const BOX: f32 = 16.0;
/// A checkbox's corner radius.
const BOX_RADIUS: f32 = 4.0;
/// An unchecked box's outline.
const BOX_STROKE: f32 = 1.0;
/// Space left of a task's box, past its level's edge, and between the box and the text.
const TASK_PAD: f32 = 13.6;
const TASK_GAP: f32 = 4.0;
/// The fold arrow's side.
const ARROW: f32 = 10.0;
/// Where a heading's fold arrow ends, left of the text; also the arrow's distance from a
/// shown marker.
const ARROW_GAP: f32 = 5.0;
/// The fold arrow's stroke, in the 24-unit box its points are in.
const ARROW_STROKE: f32 = 4.0;
/// How far past a fold arrow, left and right, a click still takes it.
const ARROW_SLOP: (f32, f32) = (6.0, 5.0);
/// Space between a folded line's text and its `…`, and how far past the dots a click takes them.
const DOTS_GAP: f32 = 8.0;
const DOTS_SLOP: f32 = 3.0;
/// The least space between a fold's arrow or dots and the pane's edge, at any zoom.
const EDGE: f32 = 2.0;
/// The room kept between a shown marker and the pane's edge.
const LEAD_MARGIN: f32 = 4.0;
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
    /// Its galley is its source: a line of an open code block, or a rule that shows it.
    pub raw: bool,
    /// Takes no room (folded away).
    pub hidden: bool,
    /// Top of the text, and the height the line takes.
    pub top: f32,
    pub height: f32,
    /// Left of the text.
    pub x: f32,
    pub galley: Option<Arc<Galley>>,
    /// The line's source marker, only while it is shown: it ends where the text starts.
    pub lead: Option<Arc<Galley>>,
    /// The marker gives its place to the fold arrow while that shows: the margin has no room for
    /// both, the caret isn't in the marker, and there is text after it.
    pub lead_yields: bool,
    /// How deep in its list the line is: 0 for the outermost, and for other lines.
    pub level: usize,
    /// How far in each level is.
    step: f32,
    /// Space above and below a list line.
    pub space: f32,
    /// `None`: nothing to fold; else whether it is folded.
    pub fold: Option<bool>,
    /// The `…` after a folded line's text.
    dots: Option<Arc<Galley>>,
    /// The pieces of what follows the marker, as shown: a piece's text is its source where
    /// the caret shows its syntax.
    pub spans: Vec<Span>,
    /// Chars of the source's marker (not in the galley, unless raw).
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
    /// The fold arrow of a line.
    Fold(usize),
    /// The dots after a folded line.
    Dots(usize),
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
}

/// The weight a heading of level `n` (1 to 6) is drawn in.
#[cfg(test)]
pub fn heading_weight(n: usize) -> u16 {
    HEADING_WEIGHT[n - 1]
}

/// The look of a `kind` line at `zoom`.
fn look(kind: LineKind, t: &Theme, zoom: f32) -> Look {
    let para = Look { size: BODY_FONT * zoom, weight: 400, mono: false, strike: false, color: t.text, lh: BODY_FONT * BODY_LINE * zoom };
    let code = BODY_FONT * CODE_SCALE * zoom;
    match kind {
        LineKind::Heading(n) => {
            let k = usize::from(n.clamp(1, 6)) - 1;
            let size = BODY_FONT * HEADING_SCALE[k] * zoom;
            Look { size, weight: HEADING_WEIGHT[k], lh: size * HEADING_LINE[k], ..para }
        }
        LineKind::Task { checked: true, .. } => Look { color: t.text_dim, strike: true, ..para },
        LineKind::Code => Look { size: code, mono: true, lh: code * BODY_LINE, ..para },
        LineKind::Fence => Look { size: code, mono: true, color: t.text_dim, lh: code * BODY_LINE, ..para },
        _ => para,
    }
}

/// How wide `text` is in `font`, trailing spaces included: the x of its end cursor.
fn measure(p: &Painter, font: FontId, text: &str) -> f32 {
    end_x(&p.layout_no_wrap(text.to_owned(), font, Color32::WHITE))
}

/// The x of the cursor after a galley's last char.
fn end_x(g: &Galley) -> f32 {
    g.pos_from_cursor(CCursor::new(g.job.text.chars().count())).min.x
}

/// How far in each list level is: [`LEVEL`], or less when the note's deepest items, zoomed in or in a
/// narrow pane, would have no room left for their text.
fn level_step(p: &Painter, kinds: &[LineKind], levels: &[usize], width: f32, zoom: f32) -> f32 {
    let room = (TEXT_ROOM.0 * BODY_FONT * zoom).min(TEXT_ROOM.1 * width);
    let nested = levels.iter().zip(kinds).filter(|(level, _)| **level > 0);
    nested.fold(LEVEL * zoom, |step, (level, kind)| {
        // (Most lines need no measuring.)
        if step * *level as f32 + (LIST_PAD + 2.0 * BODY_FONT) * zoom + room < width && !matches!(kind, LineKind::Ordered { .. }) {
            return step;
        }
        step.min(((width - room - text_x(p, *kind, 0.0, zoom)) / *level as f32).max(0.0))
    })
}

/// Where the text of a `kind` line `level` deep in its list starts, from the column's left.
/// The same whether or not its marker shows.
fn text_x(p: &Painter, kind: LineKind, base: f32, zoom: f32) -> f32 {
    let width = |s: &str| measure(p, FontId::proportional(BODY_FONT * zoom), s);
    match kind {
        LineKind::Bullet { .. } => base + LIST_PAD * zoom + width("- "),
        LineKind::Ordered { n, .. } => base + LIST_PAD * zoom + width(&format!("{n}. ")),
        LineKind::Task { .. } => base + (TASK_PAD + BOX + TASK_GAP) * zoom + width(" "),
        LineKind::Quote => QUOTE_INDENT * BODY_FONT * zoom,
        LineKind::Code | LineKind::Fence => CODE_PAD * zoom,
        LineKind::Blank | LineKind::Paragraph | LineKind::Heading(_) | LineKind::Rule => 0.0,
    }
}

/// A shown marker in its line's font, unwrapped; its font is scaled down when it is wider
/// than `room`.
fn lead_galley(p: &Painter, marker: &str, l: &Look, t: &Theme, room: f32) -> Arc<Galley> {
    let lay = |size: f32| {
        let font = font(&Look { size, ..*l }, false, false);
        p.layout_job(LayoutJob::single_section(marker.to_owned(), format(l, font, t.text_dim, false)))
    };
    let g = lay(l.size);
    let width = end_x(&g);
    if width > room { lay(l.size * room.max(1.0) / width) } else { g }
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
fn build(kind: LineKind, text: &str, reveal: Range<usize>, l: &Look, t: &Theme, wrap: f32, colors: Option<&LineColors>) -> Built {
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
    let dim = format(l, font(l, false, false), t.text_dim, false);
    // A rule is all marker: revealed, it is its source.
    if kind == LineKind::Rule {
        if !reveal.is_empty() {
            out.job.append(text, 0.0, dim);
        }
        return out;
    }
    let content = slice(marker, chars.len());
    let end = chars.len() - marker;
    // The revealed source columns, in the content's own.
    let shown = reveal.start.saturating_sub(marker)..reveal.end.saturating_sub(marker);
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
    // The hidden source `gap`, as far as it is revealed; how many chars that added.
    let syntax = |out: &mut Built, gap: Range<usize>| {
        let (a, b) = (gap.start.max(shown.start), gap.end.min(shown.end));
        if a >= b {
            return 0;
        }
        let text = slice(marker + a, marker + b);
        out.job.append(&text, 0.0, dim.clone());
        out.spans.push(Span { text, bold: false, italic: false, code: false, link: false, strike: false, src: a..b, arrow: false });
        b - a
    };
    // The source read so far, and the galley's chars.
    let (mut at, mut idx) = (0, 0);
    for mut s in inline::spans(&content) {
        idx += syntax(&mut out, at..s.src.start);
        at = s.src.end;
        let format = span_format(&s);
        if !shown.is_empty() && shown.start <= s.src.start && s.src.end <= shown.end {
            s.text = slice(marker + s.src.start, marker + s.src.end);
            s.arrow = false;
        }
        let n = s.text.chars().count();
        if s.code {
            out.codes.push(idx..idx + n);
        }
        idx += n;
        out.job.append(&s.text, 0.0, format);
        out.spans.push(s);
    }
    syntax(&mut out, at..end);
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
    let side = if pane_w < NARROW { SIDE_NARROW } else { SIDE };
    let width = (pane_w - 2.0 * side).clamp(40.0, MAX_COL * zoom);
    let left = ((pane_w - width) / 2.0).max(0.0);
    let folded_away = folds.hidden(lines, kinds);
    let levels = model::list_levels(lines, kinds);
    let step = level_step(p, kinds, &levels, width, zoom);
    let mut views: Vec<LineView> = Vec::with_capacity(lines.len());
    let mut blocks = Vec::new();
    let mut block_code = Vec::new();
    let mut y = TOP_PAD * zoom;
    // Space still owed below the last code block.
    let mut below = 0.0;
    // A line with nothing laid out yet.
    let view = |n: usize, top: f32| LineView {
        kind: kinds[n],
        raw: false,
        hidden: false,
        top,
        height: 0.0,
        x: 0.0,
        galley: None,
        lead: None,
        lead_yields: false,
        level: levels[n],
        step,
        space: 0.0,
        fold: None,
        dots: None,
        spans: Vec::new(),
        marker: 0,
        len: lines[n].chars().count(),
        codes: Vec::new(),
        pitch: look(kinds[n], t, zoom).lh,
        zoom,
    };
    let mut i = 0;
    while i < lines.len() {
        if folded_away[i] {
            views.push(LineView { hidden: true, ..view(i, y) });
            i += 1;
            continue;
        }
        if kinds[i].is_code_block() {
            let span = model::block(kinds, i);
            let open = reveal.lines.contains(&i);
            let has_code = kinds[span.clone()].contains(&LineKind::Code);
            // The block's syntax colours, by the language after its opening fence.
            let code: Vec<usize> = span.clone().filter(|&n| kinds[n] == LineKind::Code).collect();
            let lang = lines[span.start].trim_start().trim_start_matches(['`', '~']).split_whitespace().next().unwrap_or("");
            let code_text: Vec<String> = code.iter().map(|&n| lines[n].clone()).collect();
            let colors = hl.colors(p.ctx(), lang, &code_text, t);
            y += below + CODE_GAP * zoom;
            let block_top = y;
            for n in span.clone() {
                if folded_away[n] {
                    views.push(LineView { hidden: true, ..view(n, y) });
                    continue;
                }
                let l = look(kinds[n], t, zoom);
                let mut v = LineView { raw: open, x: text_x(p, kinds[n], 0.0, zoom), height: l.lh, ..view(n, y) };
                let line_colors = colors.as_ref().and_then(|c| code.binary_search(&n).ok().and_then(|k| c.get(k)));
                // The block's first two rows clear the Copy button in its corner.
                let room = if n - span.start < 2 && has_code { (COPY_SIZE + 2.0 * COPY_INSET - CODE_PAD + 4.0) * zoom } else { 0.0 };
                let b = build(kinds[n], &lines[n], 0..0, &l, t, width - 2.0 * CODE_PAD * zoom - room, line_colors);
                if !b.job.is_empty() {
                    let g = p.layout_job(b.job);
                    // A closed fence keeps its row, blank, so opening the block moves nothing.
                    v.height = g.size().y.max(l.lh);
                    v.galley = (open || kinds[n] == LineKind::Code).then_some(g);
                }
                y += v.height;
                views.push(v);
            }
            blocks.push(Rect::from_min_max(Pos2::new(0.0, block_top), Pos2::new(width, y)));
            block_code.push(code.first().map_or(span.start..span.start, |&a| a..code[code.len() - 1] + 1));
            below = CODE_GAP * zoom;
            i = span.end;
            continue;
        }
        let kind = kinds[i];
        let l = look(kind, t, zoom);
        let heading = matches!(kind, LineKind::Heading(_));
        let x = text_x(p, kind, step * levels[i] as f32, zoom);
        let shows = reveal.marker(i, kind);
        let raw = kind == LineKind::Rule && shows;
        let revealed = if raw { 0..lines[i].chars().count() } else { reveal.inline(i) };
        let b = build(kind, &lines[i], revealed, &l, t, (width - x).max(20.0), None);
        // A heading a blank line after another has that line for its space.
        let after_heading = i >= 2 && kinds[i - 1] == LineKind::Blank && matches!(kinds[i - 2], LineKind::Heading(_));
        let above = if heading && i > 0 && !after_heading { HEADING_ABOVE * zoom } else { 0.0 };
        let space = if kind.is_list() { LIST_SPACE * zoom } else { 0.0 };
        y += below + above + space;
        below = 0.0;
        let mut v = LineView { raw, x, height: l.lh, space, spans: b.spans, marker: b.marker, codes: b.codes, ..view(i, y) };
        let has_marker = heading || kind.is_list() || kind == LineKind::Quote;
        if has_marker && v.marker > 0 && (shows || heading && v.marker == v.len) {
            let marker: String = lines[i].chars().take(v.marker).collect();
            v.lead = Some(lead_galley(p, &marker, &l, t, left + x - LEAD_MARGIN * zoom));
        }
        if !b.job.is_empty() {
            let mut g = p.layout_job(b.job);
            if !v.codes.is_empty() {
                let drop = ascent(p, font(&l, false, false)) - ascent(p, font(&l, false, true));
                lower(&mut g, &v.codes, drop);
            }
            v.height = g.size().y.max(l.lh);
            v.galley = Some(g);
        }
        if (heading || kind.is_list()) && fold::foldable(lines, kinds, i) {
            v.fold = Some(folds.is_folded(i));
            let caret_in_marker = reveal.first_marker && i == reveal.lines.start;
            let room = v.lead_left().is_none_or(|x| left + x >= (ARROW_GAP + ARROW) * zoom);
            // A line that is only its marker has nothing else to show.
            v.lead_yields = heading && !room && !caret_in_marker && v.marker < v.len;
        }
        if v.fold == Some(true) {
            // In the text's row height, so they sit on its baseline.
            let dots = |l: &Look| p.layout_job(LayoutJob::single_section("…".to_owned(), format(l, font(l, false, false), t.text_dim, false)));
            // Smaller when a full row, zoomed in, leaves less than their width of margin.
            let room = left + width - EDGE * 2.0 - x - v.galley.as_ref().map_or(0.0, |g| end_x(g));
            let g = dots(&l);
            let fit = room / g.size().x;
            v.dots = Some(if fit < 1.0 { dots(&Look { size: l.size * fit.max(0.1), ..l }) } else { g });
        }
        y += v.height + space;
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

    /// Where a shown marker starts, left of the text.
    fn lead_left(&self) -> Option<f32> {
        self.lead.as_ref().map(|g| self.x - end_x(g))
    }

    /// The x of column `col` of the marker, while it is shown.
    fn lead_x(&self, col: usize) -> Option<f32> {
        self.lead.as_ref().zip(self.lead_left()).map(|(g, left)| left + g.pos_from_cursor(CCursor::new(col)).min.x)
    }

    /// The checkbox of a task line that draws one.
    pub fn checkbox(&self) -> Option<Rect> {
        (matches!(self.kind, LineKind::Task { .. }) && !self.hidden && self.lead.is_none()).then(|| {
            Rect::from_min_size(
                Pos2::new(TASK_PAD * self.zoom + self.step * self.level as f32, self.top + (self.pitch - BOX * self.zoom) / 2.0),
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
        // Left of the text on the first row is in the shown marker.
        if let (Some(g), Some(left)) = (&v.lead, v.lead_left())
            && pos.x < v.x
            && pos.y < v.top + v.pitch
        {
            return g.cursor_from_pos(Vec2::new(pos.x - left, g.size().y / 2.0)).index.min(v.marker);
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
        Some(Rect::from_min_size(Pos2::new(right - side, v.top + (v.pitch - side) / 2.0), Vec2::splat(side)))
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
            if v.checkbox().is_some_and(|r| r.expand(3.0).contains(at)) {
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
        let line = self.line_near(pos.y)?;
        Some(Hit::Text(Pos::new(line, self.col_at(line, pos))))
    }

    /// Code block `block`'s Copy button, in column coordinates: inset from the block's top-right
    /// corner.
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
        if col < v.marker
            && let Some(x) = v.lead_x(col)
        {
            return Rect::from_min_max(Pos2::new(x, v.top), Pos2::new(x, v.top + v.pitch));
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
            let marked = to.min(v.marker);
            if from < marked
                && let (Some(x0), Some(x1)) = (v.lead_x(from), v.lead_x(marked))
            {
                out.push(Rect::from_min_max(Pos2::new(x0, v.top), Pos2::new(x1, v.top + v.pitch)));
            }
            out.extend(v.idx_rects(v.col_to_idx(from), v.col_to_idx(to)).into_iter().map(|r| r.translate(off)));
            if goes_on {
                let end = self.caret_rect(line, v.len);
                out.push(Rect::from_min_max(end.min, Pos2::new(end.min.x + 5.0, end.max.y)));
            }
        }
        out
    }
}

/// Paint the layout: `origin` is where the column's top-left is on screen; `clip` the pane.
pub fn paint(p: &Painter, lay: &Layout, origin: Pos2, t: &Theme, selection: Option<(Pos, Pos)>, caret: Option<Pos>, arrows: Arrows) {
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
    // A galley, and its selected chars again, in the config's `selection-foreground`.
    let text = |pos: Pos2, g: &Arc<Galley>| {
        p.galley(pos, g.clone(), t.text);
        if let Some(color) = t.selection_text {
            let line = Rect::from_min_size(pos, g.size());
            for r in selected.iter().map(|&r| at(r)).filter(|r| r.intersects(line)) {
                let again = TextShape::new(pos, g.clone(), color).with_override_text_color(color);
                p.with_clip_rect(r.intersect(clip)).add(again);
            }
        }
    };
    for (i, v) in lay.lines.iter().enumerate().filter(|(_, v)| !v.hidden && shown(v.top, v.height)) {
        let text_at = origin + Vec2::new(v.x, v.top);
        paint_guides(p, v, origin, t);
        for r in &v.codes {
            for rect in v.glyph_rects(r.start, r.end) {
                let rect = rect.translate(text_at.to_vec2()).expand2(Vec2::new(INLINE_CODE_PAD, INLINE_CODE_PAD_Y) * v.zoom);
                p.rect_filled(rect, INLINE_CODE_RADIUS * v.zoom, Color32::from_white_alpha(INLINE_CODE_ALPHA));
            }
        }
        let arrow = lay.fold_arrow(i).and_then(|r| {
            let folded = v.fold == Some(true);
            let color = if folded {
                Some(t.accent)
            } else if arrows.hover == Some(i) {
                Some(t.text_dim)
            } else {
                arrows.touch.then(|| t.text_dim.gamma_multiply(COPY_TOUCH_ALPHA))
            };
            color.map(|c| (r, folded, c))
        });
        if let (Some(g), Some(left)) = (&v.lead, v.lead_left())
            && !(v.lead_yields && arrow.is_some())
        {
            // On the text's baseline, also when its font was scaled down.
            let own = g.job.sections[0].format.font_id.clone();
            let drop = ascent(p, font(&look(v.kind, t, v.zoom), false, false)) - ascent(p, own);
            text(origin + Vec2::new(left, v.top + drop), g);
        }
        if let Some(g) = &v.galley {
            text(text_at, g);
        }
        if !v.raw {
            paint_marker(p, v, origin, t, lay.width);
        }
        if let Some((r, folded, color)) = arrow {
            paint_arrow(p, at(r), folded, color);
        }
        if let (Some(r), Some(g)) = (lay.fold_dots(i), &v.dots) {
            p.galley(at(r).min, g.clone(), t.text_dim);
        }
    }
    if let Some(c) = caret {
        let r = at(lay.caret_rect(c.line, c.col));
        p.rect_filled(Rect::from_min_max(Pos2::new(r.min.x - 0.75, r.min.y), Pos2::new(r.min.x + 0.75, r.max.y)), 0.0, t.accent);
    }
}

/// A fold arrow in `r`: a chevron pointing down, or right when its line is folded.
fn paint_arrow(p: &Painter, r: Rect, folded: bool, color: Color32) {
    let unit = r.width() / 24.0;
    let points = [(3.0, 8.0), (12.0, 17.0), (21.0, 8.0)].map(|(x, y): (f32, f32)| {
        let d = Vec2::new(x - 12.0, y - 12.0);
        // Folded: a quarter turn counterclockwise.
        let d = if folded { Vec2::new(d.y, -d.x) } else { d };
        r.center() + d * unit
    });
    p.add(egui::Shape::line(points.to_vec(), Stroke::new(ARROW_STROKE * unit, color)));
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
    let color = t.text.gamma_multiply(GUIDE_ALPHA);
    let y = origin.y + v.top - v.space..=origin.y + v.top + v.height + v.space;
    for k in 0..v.level {
        let cx = origin.x + v.step * k as f32 + GUIDE_X * v.zoom;
        let half = GUIDE_WIDTH * v.zoom / 2.0;
        p.rect_filled(Rect::from_x_y_ranges(cx - half..=cx + half, y.clone()), 0.0, color);
    }
}

/// What stands where a rendered line's marker was: a dot, a number, a box, a bar, a rule.
/// `width` is the column's.
fn paint_marker(p: &Painter, v: &LineView, origin: Pos2, t: &Theme, width: f32) {
    let z = v.zoom;
    let cy = origin.y + v.top + v.pitch / 2.0;
    let base = origin.x + v.step * v.level as f32;
    let body = || FontId::proportional(BODY_FONT * z);
    match v.kind {
        // The quote's bar stays beside a shown marker.
        LineKind::Quote => {
            let bar = Rect::from_min_size(Pos2::new(origin.x, origin.y + v.top), Vec2::new(QUOTE_BAR * z, v.height));
            p.rect_filled(bar, 0.0, t.accent);
        }
        _ if v.lead.is_some() => {}
        LineKind::Bullet { .. } => {
            let centre = Pos2::new(base + LIST_PAD * z + measure(p, body(), "-") / 2.0, cy);
            let radius = BULLET * BODY_FONT * z / 2.0;
            let folded = v.fold == Some(true);
            if folded {
                p.circle_filled(centre, radius + HALO * z, t.accent.gamma_multiply(HALO_ALPHA));
            }
            p.circle_filled(centre, radius, if folded { t.accent } else { t.text_dim });
        }
        LineKind::Ordered { n, .. } => {
            // In the text's row height, so it sits on the text's baseline.
            let l = look(v.kind, t, z);
            let g = p.layout_job(LayoutJob::single_section(format!("{n}."), format(&l, body(), t.text_dim, false)));
            p.galley(Pos2::new(base + LIST_PAD * z, origin.y + v.top), g, t.text_dim);
        }
        LineKind::Task { checked, .. } => {
            let Some(r) = v.checkbox() else { return };
            let r = r.translate(origin.to_vec2());
            let radius = CornerRadius::same((BOX_RADIUS * z).round() as u8);
            if checked {
                p.rect_filled(r, radius, t.accent);
                let c = r.center();
                let stroke = Stroke::new(CHECK_STROKE * z, t.card);
                p.line_segment([c + Vec2::new(-3.7, 0.2) * z, c + Vec2::new(-1.1, 3.2) * z], stroke);
                p.line_segment([c + Vec2::new(-1.1, 3.2) * z, c + Vec2::new(4.3, -3.2) * z], stroke);
            } else {
                p.rect_stroke(r, radius, Stroke::new(BOX_STROKE * z, t.text_dim), StrokeKind::Inside);
            }
        }
        LineKind::Rule => {
            let line = Rect::from_center_size(Pos2::new(origin.x + width / 2.0, cy), Vec2::new(width, RULE_WIDTH * z));
            p.rect_filled(line, 0.0, t.text_dim.gamma_multiply(RULE_ALPHA));
        }
        _ => {}
    }
}
