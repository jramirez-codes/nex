//! Drawing a hunk's lines: the tint of added and removed ones, their numbers and marks,
//! and the code in its syntax colors, built once and cached between frames.

use std::ops::Range;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Vec2};

use super::DiffLayout;
use crate::git_diff::git::diff::{FileDiff, Hunk, Line, LineKind};
use crate::git_diff::syntax::Token;
use crate::git_diff::view::HUNK_CAPTION_H;
use crate::ui::theme::Theme;

/// How strongly the line's tint fills its row, its gutter and the bar at its left edge.
const ROW_TINT: f32 = 0.11;
const GUTTER_TINT: f32 = 0.08;
const EDGE_TINT: f32 = 0.9;
/// The width of the bar at a changed line's left edge.
const EDGE_W: f32 = 3.0;
/// How strongly a changed word's background is tinted.
const WORD_TINT: f32 = 0.32;
/// How much a removed line's code is softened.
const DIMMED: f32 = 0.8;

/// The color an added or removed line is tinted with.
fn line_tint(kind: LineKind, c: &Theme) -> Option<Color32> {
    match kind {
        LineKind::Added => Some(c.green),
        LineKind::Removed => Some(c.red),
        LineKind::Context => None,
    }
}

/// Each diff line's code job and line-number strings, kept between frames: laid out from
/// them every frame, rebuilt only for a new diff, code size or theme, or once a line's
/// syntax colors come in or change.
#[derive(Default)]
pub(in crate::git_diff::view) struct LineCache {
    /// The generation of the diff the lines are of (`GitDiff::diff_gen`).
    diff: u64,
    size: f32,
    /// The theme colors the jobs use.
    colors: [Color32; 8],
    /// Per hunk, per line; filled as lines come on screen.
    pub(super) hunks: Vec<Vec<Option<CachedLine>>>,
}

pub(super) struct CachedLine {
    /// `line.syntax` when built.
    syntax: Vec<(Range<usize>, Token)>,
    pub(super) job: LayoutJob,
    pub(super) old_no: Option<String>,
    pub(super) new_no: Option<String>,
}

impl LineCache {
    /// Forget everything unless it is for `diff` (of generation `diff_gen`), `size` and
    /// `c`'s colors.
    pub(super) fn sync(&mut self, diff_gen: u64, diff: &FileDiff, size: f32, c: &Theme) {
        let colors = [c.text, c.text_dim, c.green, c.red, c.yellow, c.blue, c.magenta, c.cyan];
        if self.diff == diff_gen && self.size == size && self.colors == colors && self.hunks.len() == diff.hunks.len() {
            return;
        }
        self.diff = diff_gen;
        self.size = size;
        self.colors = colors;
        self.hunks = diff.hunks.iter().map(|h| std::iter::repeat_with(|| None).take(h.lines.len()).collect()).collect();
    }

    /// Line `k` of hunk `h` (`line`), built if missing or its colors changed since.
    pub(super) fn line(&mut self, h: usize, k: usize, line: &Line, font: &FontId, c: &Theme) -> &CachedLine {
        let slot = &mut self.hunks[h][k];
        if slot.as_ref().is_some_and(|l| l.syntax != line.syntax) {
            *slot = None;
        }
        slot.get_or_insert_with(|| CachedLine {
            syntax: line.syntax.clone(),
            job: code_job(line, font, c, line_tint(line.kind, c), line.kind == LineKind::Removed),
            old_no: line.old_no.map(|n| n.to_string()),
            new_no: line.new_no.map(|n| n.to_string()),
        })
    }
}

/// What every hunk's lines are drawn with, the same for all hunks of a frame.
pub(super) struct LinesCtx<'a> {
    pub(super) p: &'a Painter,
    pub(super) view: Rect,
    pub(super) layout: &'a DiffLayout,
    pub(super) theme: &'a Theme,
}

/// The lines of `h` (hunk `h_index`) that show in `cx.view`, drawn in its `card`: tint,
/// numbers, mark and code.
pub(super) fn hunk_lines(cx: &LinesCtx, card: Rect, h: &Hunk, h_index: usize, cache: &mut LineCache) {
    let LinesCtx { p, view, layout: l, theme: c } = *cx;
    let inner = p.with_clip_rect(card.shrink(1.0).intersect(view));
    let lines_top = card.top() + HUNK_CAPTION_H;
    let first = (((view.top() - lines_top) / l.line_h).floor().max(0.0)) as usize;
    let last = ((((view.bottom() - lines_top) / l.line_h).ceil()) as usize).min(h.lines.len());
    let code_clip = inner.with_clip_rect(
        Rect::from_min_max(Pos2::new(l.card_x0 + l.gutter + 4.0, view.top()), Pos2::new(l.card_x1 - 1.0, view.bottom())).intersect(card),
    );
    let plain_numbers = c.text_dim.gamma_multiply(0.65);
    for (k, line) in h.lines.iter().enumerate().take(last).skip(first) {
        let ly = lines_top + k as f32 * l.line_h;
        let row = Rect::from_min_size(Pos2::new(card.left(), ly), Vec2::new(card.width(), l.line_h));
        let tint = line_tint(line.kind, c);
        let mark = match line.kind {
            LineKind::Added => "+",
            LineKind::Removed => "−",
            LineKind::Context => "",
        };
        if let Some(t) = tint {
            inner.rect_filled(row, 0, t.gamma_multiply(ROW_TINT));
            let gut = Rect::from_min_size(row.min, Vec2::new(l.gutter, l.line_h));
            inner.rect_filled(gut, 0, t.gamma_multiply(GUTTER_TINT));
            inner.rect_filled(Rect::from_min_size(row.min, Vec2::new(EDGE_W, l.line_h)), 0, t.gamma_multiply(EDGE_TINT));
        }
        let cy = row.center().y;
        let num_color = tint.map_or(plain_numbers, |t| t.gamma_multiply(0.75));
        let cached = cache.line(h_index, k, line, &l.code, c);
        for (n, col) in [(&cached.old_no, 0.0), (&cached.new_no, 1.0)] {
            if let Some(n) = n {
                let right = card.left() + 6.0 + l.col_w * (col + 1.0) - 6.0;
                // `text` makes the string itself: handing it one would only be copied again.
                inner.text(Pos2::new(right, cy), Align2::RIGHT_CENTER, n.as_str(), l.small.clone(), num_color);
            }
        }
        if let Some(t) = tint {
            inner.text(Pos2::new(l.code_x - 9.0, cy), Align2::CENTER_CENTER, mark, l.small.clone(), t.gamma_multiply(0.9));
        }
        let galley = code_clip.layout_job(cached.job.clone());
        let gy = cy - galley.size().y / 2.0;
        let end_x = l.code_x - l.sx + galley.size().x;
        code_clip.galley(Pos2::new(l.code_x - l.sx, gy), galley, c.text);
        if line.no_newline {
            code_clip.text(
                Pos2::new(end_x + 10.0, cy),
                Align2::LEFT_CENTER,
                "No newline at end of file",
                FontId::proportional(10.5),
                c.text_dim.gamma_multiply(0.7),
            );
        }
    }
}

/// A token's color, from the terminal palette.
pub(crate) fn token_color(t: Token, c: &Theme) -> Color32 {
    match t {
        Token::Keyword => c.magenta,
        Token::String => c.green,
        Token::Comment => c.text_dim.gamma_multiply(0.85),
        Token::Number | Token::Constant => c.yellow,
        Token::Function => c.blue,
        Token::Type => c.cyan,
        Token::Attribute => c.yellow.gamma_multiply(0.8),
        Token::Operator | Token::Punct => c.text.gamma_multiply(0.75),
    }
}

/// `color` lifted toward white (changed words stand out on their tint).
pub(super) fn brighten(color: Color32) -> Color32 {
    crate::ui::theme::lighten(color, 0.35)
}

/// One line of code in its syntax colors, with its changed words on a stronger tint.
/// `dim` softens the colors (removed lines, so the new code reads first).
pub(super) fn code_job(line: &Line, font: &FontId, c: &Theme, tint: Option<Color32>, dim: bool) -> LayoutJob {
    let text = line.text.as_str();
    let ok = |r: &Range<usize>| r.start < r.end && r.end <= text.len() && text.is_char_boundary(r.start) && text.is_char_boundary(r.end);
    let emphasis: Vec<&Range<usize>> = line.emphasis.iter().filter(|r| ok(r)).collect();
    let syntax: Vec<&(Range<usize>, Token)> = line.syntax.iter().filter(|(r, _)| ok(r)).collect();

    // Cut the line wherever a token or a changed word starts or ends.
    let mut cuts: Vec<usize> = vec![0, text.len()];
    cuts.extend(emphasis.iter().flat_map(|r| [r.start, r.end]));
    cuts.extend(syntax.iter().flat_map(|(r, _)| [r.start, r.end]));
    cuts.sort_unstable();
    cuts.dedup();

    let background = tint.map_or(Color32::TRANSPARENT, |t| t.gamma_multiply(WORD_TINT));
    let mut job = LayoutJob::default();
    let (mut si, mut ei) = (0, 0);
    for w in cuts.windows(2) {
        let (a, b) = (w[0], w[1]);
        while si < syntax.len() && syntax[si].0.end <= a {
            si += 1;
        }
        while ei < emphasis.len() && emphasis[ei].end <= a {
            ei += 1;
        }
        let token = syntax.get(si).filter(|(r, _)| r.start <= a).map(|(_, t)| *t);
        let strong = emphasis.get(ei).is_some_and(|r| r.start <= a);
        let mut color = token.map_or(c.text, |t| token_color(t, c));
        if dim {
            color = color.gamma_multiply(DIMMED);
        }
        let format = if strong {
            TextFormat { font_id: font.clone(), color: brighten(color), background, ..Default::default() }
        } else {
            TextFormat { font_id: font.clone(), color, ..Default::default() }
        };
        job.append(&text[a..b], 0.0, format);
    }
    if job.sections.is_empty() {
        job.append(" ", 0.0, TextFormat { color: Color32::TRANSPARENT, ..TextFormat::simple(FontId::proportional(10.0), c.text) });
    }
    job
}
