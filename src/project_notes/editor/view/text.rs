//! One line's text as a galley: the look its kind gives it ([`look`]), and its rendered text, with
//! the syntax the caret shows left in ([`build`]).

use std::ops::Range;
use std::sync::Arc;

use egui::emath::GuiRounding;
use egui::text::{CCursor, LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, FontId, Galley, Painter, Stroke};

use crate::project_notes::editor::model::inline::{self, Span};
use crate::project_notes::editor::model::{self, LineKind};
use crate::project_notes::editor::view::highlight::LineColors;
use crate::project_notes::editor::view::sizes::*;
use crate::ui::surfaces::paint::bold;
use crate::ui::theme::Theme;

/// How a line is drawn: sizes already scaled by the zoom.
pub(super) struct Look {
    pub(super) size: f32,
    /// 400 for body text; headings carry [`HEADING_WEIGHT`].
    pub(super) weight: u16,
    pub(super) mono: bool,
    pub(super) strike: bool,
    pub(super) color: Color32,
    pub(super) lh: f32,
}

/// The look of a `kind` line at `zoom`.
pub(super) fn look(kind: LineKind, t: &Theme, zoom: f32) -> Look {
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
        LineKind::TableHead => Look { weight: TABLE_HEAD_WEIGHT, ..para },
        _ => para,
    }
}

/// How wide `text` is in `font`, trailing spaces included: the x of its end cursor.
pub(super) fn measure(p: &Painter, font: FontId, text: &str) -> f32 {
    end_x(&p.layout_no_wrap(text.to_owned(), font, Color32::WHITE))
}

/// The x of the cursor after a galley's last char.
pub(super) fn end_x(g: &Galley) -> f32 {
    g.pos_from_cursor(CCursor::new(g.job.text.chars().count())).min.x
}

pub(super) fn font(l: &Look, bold_text: bool, code: bool) -> FontId {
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

pub(super) fn format(l: &Look, font: FontId, color: Color32, italics: bool) -> TextFormat {
    TextFormat { font_id: font, color, italics, line_height: Some(l.lh), valign: Align::Center, ..TextFormat::default() }
}

/// A line's text to lay out, and what of the source is in it (see `LineView`).
pub(super) struct Built {
    pub(super) job: LayoutJob,
    pub(super) spans: Vec<Span>,
    pub(super) codes: Vec<Range<usize>>,
    /// Galley char ranges of links, to underline (see `paint`).
    pub(super) links: Vec<Range<usize>>,
    pub(super) marker: usize,
}

/// The job for one line: rendered, or raw with its syntax in the dim colour.
pub(super) fn build(kind: LineKind, text: &str, reveal: Range<usize>, l: &Look, t: &Theme, wrap: f32, colors: Option<&LineColors>) -> Built {
    let mut job = LayoutJob { wrap: TextWrapping::wrap_at_width(wrap), ..LayoutJob::default() };
    job.break_on_newline = false;
    let chars: Vec<char> = text.chars().collect();
    let mut out = Built { job, spans: Vec::new(), codes: Vec::new(), links: Vec::new(), marker: 0 };
    let slice = |a: usize, b: usize| -> String { chars[a..b].iter().collect() };
    if kind.is_code_block() {
        append_code(&mut out.job, &chars, l, colors);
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
        let color = if s.link.is_some() { t.accent } else { l.color };
        let mut f = format(l, font(l, s.bold, s.code), color, s.italic);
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
        out.spans.push(Span { text, bold: false, italic: false, code: false, link: None, strike: false, src: a..b, arrow: false });
        b - a
    };
    // The source read so far, and the galley's chars.
    let (mut at, mut idx) = (0, 0);
    let spans = inline::spans(&content);
    let spans = if kind.is_table() { model::table::unescape_pipes(spans) } else { spans };
    for mut s in spans {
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
        if s.link.is_some() {
            out.links.push(idx..idx + n);
        }
        idx += n;
        out.job.append(&s.text, 0.0, format);
        out.spans.push(s);
    }
    syntax(&mut out, at..end);
    out
}

/// A code line, in its syntax colours (char ranges) and the rest in the code's colour.
fn append_code(job: &mut LayoutJob, chars: &[char], l: &Look, colors: Option<&LineColors>) {
    let slice = |r: Range<usize>| -> String { chars[r].iter().collect() };
    let plain = format(l, font(l, false, false), l.color, false);
    let mut at = 0;
    for (r, color) in colors.map(|c| c.as_slice()).unwrap_or_default() {
        let (start, end) = (r.start.min(chars.len()).max(at), r.end.min(chars.len()));
        if start >= end {
            continue;
        }
        if start > at {
            job.append(&slice(at..start), 0.0, plain.clone());
        }
        job.append(&slice(start..end), 0.0, TextFormat { color: *color, ..plain.clone() });
        at = end;
    }
    if at < chars.len() {
        job.append(&slice(at..chars.len()), 0.0, plain);
    }
}

/// How far below its row's top egui puts the baseline of `font` in a line that looks like `l`, in
/// whole pixels.
fn baseline(p: &Painter, l: &Look, font: FontId) -> f32 {
    let format = format(l, font, Color32::WHITE, false);
    p.layout_job(LayoutJob::single_section("x".to_owned(), format)).rows[0].glyphs[0].pos.y
}

/// Put all the letters of `galley`, the text of `spans` in a line that looks like `l`, on the
/// baseline of the line's own font. egui puts each font's baseline its own ascent below the row's
/// top, whatever `valign` says when the line heights are equal: inline code's smaller font sits
/// high, and a bold font that has another ascent than the regular one (macOS's) is off too.
pub(super) fn level(p: &Painter, galley: &mut Arc<Galley>, spans: &[Span], l: &Look) {
    let own = font(l, false, false);
    let mut idx = 0;
    for s in spans {
        let from = idx;
        idx += s.text.chars().count();
        let font = font(l, s.bold, s.code);
        if font == own {
            continue;
        }
        let drop = baseline(p, l, own.clone()) - baseline(p, l, font);
        if drop != 0.0 {
            lower(galley, from..idx, drop);
        }
    }
}

/// Where a line's letters are in its rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seat {
    /// Where its galley has the first row's baseline.
    pub baseline: f32,
    /// How far below where its galley has them they are drawn, in whole pixels.
    pub drop: f32,
    /// The middle of its first row's capitals as drawn, from the row's top.
    pub middle: f32,
}

/// Where the letters of a line that looks like `l` go: the middle of a capital, from the baseline
/// to its top, in the middle of the row. egui leaves all the room a tall line has below its
/// letters, which puts them above the middle, where a bullet or a checkbox is.
pub(super) fn seat(p: &Painter, l: &Look) -> Seat {
    // In the line's own format: how a row's height rounds moves the baseline.
    let format = format(l, font(l, false, false), Color32::WHITE, false);
    let g = p.layout_job(LayoutJob::single_section("H".to_owned(), format));
    let capital = &g.rows[0].glyphs[0];
    let high = capital.pos.y + capital.uv_rect.offset.y + capital.uv_rect.size.y / 2.0;
    // (The row's own height: egui rounds the line's to a pixel and then to 1/32 of a point.)
    let drop = (g.rows[0].size.y / 2.0 - high).round_to_pixels(p.pixels_per_point());
    Seat { baseline: capital.pos.y, drop, middle: high + drop }
}

/// Move the glyphs of the chars `range` down by `drop`. The rows keep their heights.
fn lower(galley: &mut Arc<Galley>, range: Range<usize>, drop: f32) {
    let galley = Arc::make_mut(galley);
    let mut start = 0;
    for placed in &mut galley.rows {
        let row = Arc::make_mut(&mut placed.row);
        let chars = row.glyphs.len();
        for (i, glyph) in row.glyphs.iter_mut().enumerate() {
            if !range.contains(&(start + i)) {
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
