//! The Changes pane's diff column: the selected file's header and its hunks, syntax
//! colored.

use std::ops::Range;
use std::sync::Arc;

use egui::epaint::CornerRadius;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};

use crate::git_diff::git::diff::{FileDiff, Hunk, Line, LineKind};
use crate::git_diff::git::status::Snapshot;
use crate::git_diff::syntax::Token;
use crate::git_diff::view::{
    FILE_HEADER_H, Frame, Glyph, HUNK_CAPTION_H, HUNK_GAP, HUNK_PAD_BOTTOM, HUNK_RADIUS, SIDE, change_color, counts_text, message, mono, opaque,
};
use crate::git_diff::{Column, GitDiff, Sel};
use crate::ui::file_icons::{file_glyph, paint_glyph};
use crate::ui::theme::{HAIRLINE, HOVER, Theme, white_alpha};
use crate::ui::widgets::{HoverShape, IconButton, ScrollSpan, overlay_scrollbar};
use crate::ui::{icons, paint};

impl GitDiff {
    /// The selected file's header and diff.
    pub(super) fn diff_column(&mut self, f: &Frame, p: &Painter, area: Rect, snap: &Snapshot, back: bool) {
        let c = f.c;
        let ui = f.ui;
        let ctx = ui.ctx().clone();
        let Some(file) = self.selected.as_ref().and_then(|s| crate::git_diff::find(snap, s)).cloned() else {
            message(p, area, c, Glyph::File, "No File Selected", "");
            return;
        };
        let header = Rect::from_min_size(area.min, Vec2::new(area.width(), FILE_HEADER_H));
        let view = Rect::from_min_max(Pos2::new(area.left(), header.bottom()), area.max);

        let diff = self.diff.as_ref().filter(|(s, _)| *s == Sel::of(&file)).map(|(_, d)| Arc::clone(d));
        if let Some(arc) = &diff
            && let Ok(d) = arc.as_ref()
        {
            self.diff_body(f, p, view, d, Arc::as_ptr(arc) as usize, self.diff_gen);
        } else {
            self.view.hunk_tops.clear();
            match diff.as_deref() {
                Some(Err(e)) => message(p, view, c, Glyph::Warning, "Couldn't Load the Diff", e),
                _ => {
                    // Usually only a frame or two; a spinner only if it takes a while.
                    if self.diff_job.running() {
                        ctx.request_repaint();
                    }
                }
            }
        }

        // The sticky header goes on top, casting a shadow once the diff scrolls under it.
        p.rect_filled(header, 0, opaque(c.card));
        let scrolled = (self.diff_scroll.pos / 24.0).clamp(0.0, 1.0);
        if scrolled > 0.0 {
            for k in 0..6 {
                let y = header.bottom() + k as f32;
                let a = (28.0 * scrolled * (1.0 - k as f32 / 6.0)) as u8;
                p.line_segment([Pos2::new(header.left(), y), Pos2::new(header.right(), y)], Stroke::new(1.0_f32, Color32::from_black_alpha(a)));
            }
        }
        p.line_segment([header.left_bottom(), header.right_bottom()], Stroke::new(1.0_f32, HAIRLINE));
        let mut x = header.left() + SIDE;
        let cy = header.center().y;
        if back {
            let r = Rect::from_center_size(Pos2::new(x + 10.0, cy), Vec2::splat(28.0));
            if IconButton::new(r, f.id("back"), c.text_dim, c.text_bright)
                .icon_rect(r.shrink(8.0))
                .hover(HoverShape::Rounded(8), HOVER)
                .tooltip("Back to Changes  (Esc)")
                .show(ui, p, icons::icon_chevron_left)
            {
                self.show_detail = false;
                self.focus = Column::List;
            }
            x = r.right() + 6.0;
        }

        // Right side: the change kind and the line counts with their share bar.
        let mut right = header.right() - SIDE;
        if let Some((added, removed)) = file.counts {
            let bar = Rect::from_min_size(Pos2::new(right - 44.0, cy - 2.5), Vec2::new(44.0, 5.0));
            share_bar(p, bar, added, removed, c);
            right = bar.left() - 10.0;
            right = counts_text(p, Pos2::new(right, cy), added, removed, 11.5, c, false) - 10.0;
        }
        let color = change_color(file.change, c);
        let kind = p.layout_no_wrap(file.change.describe().to_string(), FontId::proportional(11.0), color);
        let pill = Rect::from_min_size(Pos2::new(right - kind.size().x - 16.0, cy - 10.0), Vec2::new(kind.size().x + 16.0, 20.0));
        if pill.left() > x + 120.0 {
            p.rect_filled(pill, 10, color.gamma_multiply(0.14));
            p.galley(Pos2::new(pill.left() + 8.0, cy - kind.size().y / 2.0), kind, color);
            right = pill.left() - 12.0;
        }

        // Left side: icon, name, folder.
        let (glyph, glyph_color) = file_glyph(file.name(), false).unwrap_or(('\u{f15b}', c.text_dim));
        paint_glyph(p, Pos2::new(x + 8.0, cy), 15.0, glyph, glyph_color);
        x += 26.0;
        let name_font = paint::bold(13.5);
        let name = match &file.orig {
            Some(orig) => format!("{} ← {}", file.name(), orig.rsplit('/').next().unwrap_or(orig)),
            None => file.name().to_string(),
        };
        // Laid out once: drawn as it is when it fits, faded out at the end when it doesn't.
        let name_galley = p.layout_no_wrap(name.clone(), name_font.clone(), c.text_bright);
        let name_w = name_galley.size().x;
        let room = (right - x).max(0.0);
        if name_w <= room {
            p.galley(Pos2::new(x, cy - name_galley.size().y / 2.0), name_galley, c.text_bright);
        } else {
            paint::faded_text(p, Pos2::new(x, cy), &name, name_font, c.text_bright, room, 20.0);
        }
        let folder = file.folder();
        if !folder.is_empty() && room - name_w > 40.0 {
            let fx = x + name_w + 10.0;
            paint::faded_text(p, Pos2::new(fx, cy + 0.5), folder, FontId::proportional(12.0), c.text_dim, right - fx, 20.0);
        }
    }

    /// Hunk cards, only the visible lines laid out.
    /// `key` identifies the diff, to remember its widest line; `diff_gen` to keep its lines.
    fn diff_body(&mut self, f: &Frame, p: &Painter, view: Rect, d: &FileDiff, key: usize, diff_gen: u64) {
        let c = f.c;
        let ui = f.ui;
        let fade = self.view.fade.value(ui.ctx(), 1.0);
        let mut p = p.with_clip_rect(view.intersect(f.clip));
        p.multiply_opacity(fade);

        if d.binary {
            message(&p, view, c, Glyph::File, "Binary File", "Its contents can't be shown as text.");
            return;
        }
        if d.hunks.is_empty() {
            message(&p, view, c, Glyph::File, "No Content Changes", "Only the file's mode or name changed.");
            return;
        }
        self.view.lines.sync(diff_gen, d, f.code, c);

        let l = self.diff_layout(f, &p, view, d, key);
        for (h_index, (h, &top)) in d.hunks.iter().zip(&l.tops).enumerate() {
            let card_top = l.origin + top;
            let card = Rect::from_min_max(Pos2::new(l.card_x0, card_top), Pos2::new(l.card_x1, card_top + l.card_height(h)));
            if card.bottom() < view.top() || card.top() > view.bottom() {
                continue;
            }
            hunk_card(&p, card, h, c);
            hunk_lines(&p, view, card, h, h_index, &mut self.view.lines, &l, c);
        }
        if d.truncated {
            let y = l.origin + l.content_h - 30.0;
            p.text(
                Pos2::new(view.center().x, y),
                Align2::CENTER_CENTER,
                format!("Diff cut off after {} lines", d.line_count()),
                FontId::proportional(12.0),
                c.text_dim,
            );
        }
        let span = ScrollSpan { offset: self.diff_scroll.pos, content: l.content_h, view: view.height() };
        if let Some(to) = overlay_scrollbar(ui, &p, view, f.id("diff-bar"), span, &mut self.view.diff_active) {
            self.diff_scroll.set(to);
        }
    }

    /// Measure the diff, place its hunk cards and apply this frame's scrolling (the wheel,
    /// keys (eased), a finger), leaving what `ViewState` keeps of it up to date.
    fn diff_layout(&mut self, f: &Frame, p: &Painter, view: Rect, d: &FileDiff, key: usize) -> DiffLayout {
        let ui = f.ui;
        let size = f.code;
        let code = mono(size);
        let small = mono((size - 1.5).max(7.0));
        let line_h = (size * 1.6).round();
        let char_w = p.layout_no_wrap("0".into(), code.clone(), f.c.text).size().x;
        let num_w = p.layout_no_wrap("0".into(), small.clone(), f.c.text).size().x;
        self.view.line_height = line_h;
        self.view.diff_view_height = view.height();

        // Gutter: old and new line numbers, wide enough for the biggest.
        let biggest = d.hunks.iter().map(|h| (h.old_start + h.old_len).max(h.new_start + h.new_len)).max().unwrap_or(1);
        let digits = biggest.to_string().len().max(3) as f32;
        let col_w = digits * num_w + 12.0;
        let card_x0 = view.left() + SIDE;
        let card_x1 = view.right() - SIDE;
        let gutter = 6.0 + col_w * 2.0;
        let code_x = card_x0 + gutter + 12.0;
        let mut l = DiffLayout {
            code,
            small,
            line_h,
            col_w,
            gutter,
            card_x0,
            card_x1,
            code_x,
            tops: Vec::with_capacity(d.hunks.len()),
            content_h: 0.0,
            origin: 0.0,
            sx: 0.0,
        };

        // Positions of every hunk card, in content coordinates.
        let mut y = 0.0;
        for h in &d.hunks {
            y += HUNK_GAP;
            l.tops.push(y);
            y += l.card_height(h);
        }
        l.content_h = y + HUNK_GAP + if d.truncated { 40.0 } else { 0.0 };
        self.view.hunk_tops.clear();
        self.view.hunk_tops.extend(l.tops.iter().map(|t| t - HUNK_GAP));

        // Scrolling: the wheel, keys (eased), the scrollbar.
        let hovered = ui.rect_contains_pointer(view);
        if hovered && !ui.input(|i| i.modifiers.command) {
            let d = ui.input(|i| i.smooth_scroll_delta);
            if d != Vec2::ZERO {
                self.diff_scroll.by(-d.y);
                self.diff_scroll_x -= d.x;
                self.view.diff_active = ui.input(|i| i.time);
            }
        }
        let pan = self.view.diff_pan.delta(ui, view);
        if pan != 0.0 {
            self.diff_scroll.by(pan);
            self.view.diff_active = ui.input(|i| i.time);
        }
        let max = (l.content_h - view.height()).max(0.0);
        if self.diff_scroll.target < 0.0 || self.diff_scroll.target > max {
            self.view.diff_pan.stop();
        }
        self.diff_scroll.clamp(max);
        if self.diff_scroll.step(ui.ctx()) {
            self.view.diff_active = ui.input(|i| i.time);
        }
        let widest = match self.view.widest {
            Some((k, w)) if k == key => w,
            _ => {
                let w = d.hunks.iter().flat_map(|h| &h.lines).map(|l| l.text.chars().count()).max().unwrap_or(0);
                self.view.widest = Some((key, w));
                w
            }
        };
        let max_x = (widest as f32 * char_w + 40.0 - (card_x1 - code_x)).max(0.0);
        self.diff_scroll_x = self.diff_scroll_x.clamp(0.0, max_x);
        l.sx = self.diff_scroll_x;
        l.origin = view.top() - self.diff_scroll.pos;
        // The background colorer works from the topmost hunk on screen down.
        let first_visible = l.tops.iter().zip(&d.hunks).position(|(&t, h)| l.origin + t + l.card_height(h) >= view.top());
        self.color_focus.store(first_visible.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
        l
    }
}

/// Where a diff's parts go this frame, and the fonts they are drawn in.
struct DiffLayout {
    code: FontId,
    /// Line numbers and the `+` / `−` marks.
    small: FontId,
    line_h: f32,
    /// One line-number column's width.
    col_w: f32,
    /// Both line-number columns.
    gutter: f32,
    card_x0: f32,
    card_x1: f32,
    /// Where code starts, before horizontal scrolling.
    code_x: f32,
    /// Each hunk card's top, in content coordinates.
    tops: Vec<f32>,
    content_h: f32,
    /// The screen y of content coordinate 0 (the view's top less the scroll position).
    origin: f32,
    /// How far the code is scrolled sideways.
    sx: f32,
}

impl DiffLayout {
    fn card_height(&self, h: &Hunk) -> f32 {
        HUNK_CAPTION_H + h.lines.len() as f32 * self.line_h + HUNK_PAD_BOTTOM
    }
}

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
pub(super) struct LineCache {
    /// The generation of the diff the lines are of (`GitDiff::diff_gen`).
    diff: u64,
    size: f32,
    /// The theme colors the jobs use.
    colors: [Color32; 8],
    /// Per hunk, per line; filled as lines come on screen.
    hunks: Vec<Vec<Option<CachedLine>>>,
}

struct CachedLine {
    /// `line.syntax` when built.
    syntax: Vec<(Range<usize>, Token)>,
    job: LayoutJob,
    old_no: Option<String>,
    new_no: Option<String>,
}

impl LineCache {
    /// Forget everything unless it is for `diff` (of generation `diff_gen`), `size` and
    /// `c`'s colors.
    fn sync(&mut self, diff_gen: u64, diff: &FileDiff, size: f32, c: &Theme) {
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
    fn line(&mut self, h: usize, k: usize, line: &Line, font: &FontId, c: &Theme) -> &CachedLine {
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

/// The lines of `h` (hunk `h_index`) that show in `view`, drawn in its `card`: tint,
/// numbers, mark and code.
#[allow(clippy::too_many_arguments)]
fn hunk_lines(p: &Painter, view: Rect, card: Rect, h: &Hunk, h_index: usize, cache: &mut LineCache, l: &DiffLayout, c: &Theme) {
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
            inner.rect_filled(row, 0, t.gamma_multiply(0.11));
            let gut = Rect::from_min_size(row.min, Vec2::new(l.gutter, l.line_h));
            inner.rect_filled(gut, 0, t.gamma_multiply(0.08));
            inner.rect_filled(Rect::from_min_size(row.min, Vec2::new(3.0, l.line_h)), 0, t.gamma_multiply(0.9));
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

/// A slim capsule split between additions (green) and removals (red).
fn share_bar(p: &Painter, r: Rect, added: u32, removed: u32, c: &Theme) {
    p.rect_filled(r, 3, white_alpha(16));
    let total = (added + removed) as f32;
    if total <= 0.0 {
        return;
    }
    let split = r.left() + r.width() * added as f32 / total;
    let clip = p.with_clip_rect(r);
    if added > 0 {
        clip.rect_filled(Rect::from_min_max(r.min, Pos2::new(split, r.bottom())), CornerRadius { nw: 3, sw: 3, ne: 0, se: 0 }, c.green);
    }
    if removed > 0 {
        clip.rect_filled(Rect::from_min_max(Pos2::new(split, r.top()), r.max), CornerRadius { nw: 0, sw: 0, ne: 3, se: 3 }, c.red);
    }
    // Keep a hairline gap between the two, like a segmented gauge.
    if added > 0 && removed > 0 {
        clip.line_segment([Pos2::new(split, r.top()), Pos2::new(split, r.bottom())], Stroke::new(1.5_f32, opaque(c.card)));
    }
}

/// A hunk's rounded card and its caption: the enclosing function, and the line ranges.
fn hunk_card(p: &Painter, card: Rect, h: &Hunk, c: &Theme) {
    p.rect_filled(card, HUNK_RADIUS, white_alpha(5));
    p.rect_stroke(card, HUNK_RADIUS, Stroke::new(1.0_f32, white_alpha(13)), StrokeKind::Inside);
    let cap = Rect::from_min_size(card.min, Vec2::new(card.width(), HUNK_CAPTION_H));
    p.rect_filled(cap, CornerRadius { nw: HUNK_RADIUS, ne: HUNK_RADIUS, sw: 0, se: 0 }, white_alpha(4));
    p.line_segment([cap.left_bottom() + Vec2::new(1.0, 0.0), cap.right_bottom() - Vec2::new(1.0, 0.0)], Stroke::new(1.0_f32, white_alpha(10)));
    let cy = cap.center().y;
    let ranges = format!("−{},{}  +{},{}", h.old_start, h.old_len, h.new_start, h.new_len);
    let rg = p.layout_no_wrap(ranges, mono(10.5), c.text_dim.gamma_multiply(0.7));
    let rx = cap.right() - 12.0 - rg.size().x;
    let rgh = rg.size().y;
    p.galley(Pos2::new(rx, cy - rgh / 2.0), rg, c.text_dim);
    let label = if h.context.is_empty() {
        let end = h.new_start + h.new_len.saturating_sub(1);
        if h.new_len <= 1 { format!("Line {}", h.new_start) } else { format!("Lines {}–{end}", h.new_start) }
    } else {
        h.context.clone()
    };
    let font = if h.context.is_empty() { FontId::proportional(12.0) } else { mono(11.5) };
    paint::faded_text(p, Pos2::new(cap.left() + 12.0, cy), &label, font, c.text_dim, (rx - cap.left() - 24.0).max(0.0), 20.0);
}

/// A token's color, from the terminal palette.
fn token_color(t: Token, c: &Theme) -> Color32 {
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
fn brighten(color: Color32) -> Color32 {
    crate::ui::theme::lighten(color, 0.35)
}

/// One line of code in its syntax colors, with its changed words on a stronger tint.
/// `dim` softens the colors (removed lines, so the new code reads first).
fn code_job(line: &Line, font: &FontId, c: &Theme, tint: Option<Color32>, dim: bool) -> LayoutJob {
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

    let background = tint.map_or(Color32::TRANSPARENT, |t| t.gamma_multiply(0.32));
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
            color = color.gamma_multiply(0.8);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn theme() -> Theme {
        let k = |v: u8| Color32::from_rgb(v, v, v);
        Theme {
            window: k(0),
            card: k(10),
            text: k(200),
            text_bright: k(250),
            text_dim: k(120),
            green: k(1),
            red: k(2),
            yellow: k(3),
            blue: k(4),
            magenta: k(5),
            cyan: k(6),
        }
    }

    #[test]
    fn code_job_merges_tokens_and_emphasis() {
        // "let é = 1;": keyword "let", changed word "é = 1" crossing into the number.
        let text = "let é = 1;".to_string();
        let one = text.find('1').unwrap();
        let line = Line {
            kind: LineKind::Added,
            old_no: None,
            new_no: Some(1),
            emphasis: std::iter::once(4..one + 1).collect(),
            syntax: vec![(0..3, Token::Keyword), (one..one + 1, Token::Number)],
            text,
            no_newline: false,
        };
        let c = theme();
        let job = code_job(&line, &mono(12.0), &c, Some(c.green), false);
        let parts: Vec<(&str, Color32, bool)> =
            job.sections.iter().map(|s| (&job.text[s.byte_range.clone()], s.format.color, s.format.background != Color32::TRANSPARENT)).collect();
        assert_eq!(
            parts,
            vec![
                ("let", c.magenta, false),
                (" ", c.text, false),
                ("é = ", brighten(c.text), true),
                ("1", brighten(c.yellow), true),
                (";", c.text, false),
            ]
        );
    }

    fn plain_line(text: &str) -> Line {
        Line {
            kind: LineKind::Context,
            old_no: Some(1),
            new_no: Some(1),
            text: text.to_string(),
            emphasis: Vec::new(),
            syntax: Vec::new(),
            no_newline: false,
        }
    }

    fn one_hunk(lines: Vec<Line>) -> FileDiff {
        let n = lines.len() as u32;
        let hunk = Hunk { old_start: 1, old_len: n, new_start: 1, new_len: n, context: String::new(), lines, colored: false };
        FileDiff { hunks: vec![hunk], ..Default::default() }
    }

    fn first_color(l: &CachedLine) -> Color32 {
        l.job.sections[0].format.color
    }

    #[test]
    fn line_cache_keeps_jobs_until_colors_arrive() {
        let d = one_hunk(vec![plain_line("let a = 1;"), plain_line("let b = 2;")]);
        let (c, font) = (theme(), mono(12.0));
        let mut cache = LineCache::default();
        cache.sync(1, &d, 12.0, &c);
        assert_eq!(first_color(cache.line(0, 0, &d.hunks[0].lines[0], &font, &c)), c.text);

        let mut colored = d.hunks[0].lines[0].clone();
        colored.syntax = vec![(0..3, Token::Keyword)];
        let built = cache.line(0, 0, &colored, &font, &c);
        assert_eq!(first_color(built), c.magenta);
        let sections = built.job.sections.clone();
        assert_eq!(cache.line(0, 0, &colored, &font, &c).job.sections, sections);

        // As many tokens, but another one: rebuilt too.
        colored.syntax = vec![(0..3, Token::String)];
        assert_eq!(first_color(cache.line(0, 0, &colored, &font, &c)), c.green);
    }

    #[test]
    fn line_cache_resets_for_another_diff_size_or_theme() {
        let d = one_hunk(vec![Line { kind: LineKind::Added, ..plain_line("let a = 1;") }]);
        let (c, font) = (theme(), mono(12.0));
        let line = &d.hunks[0].lines[0];
        let mut cache = LineCache::default();
        let fill = |cache: &mut LineCache| {
            cache.sync(1, &d, 12.0, &c);
            cache.line(0, 0, line, &font, &c);
        };

        fill(&mut cache);
        cache.sync(1, &d, 12.0, &theme());
        assert!(cache.hunks[0][0].is_some());

        cache.sync(2, &d, 12.0, &c);
        assert!(cache.hunks[0][0].is_none());

        fill(&mut cache);
        cache.sync(1, &d, 14.0, &c);
        assert!(cache.hunks[0][0].is_none());
        assert_eq!(cache.line(0, 0, line, &mono(14.0), &c).job.sections[0].format.font_id, mono(14.0));

        fill(&mut cache);
        let other = Theme { green: Color32::from_rgb(9, 9, 9), ..theme() };
        let before = cache.line(0, 0, line, &font, &c).job.sections[0].format.clone();
        cache.sync(1, &d, 12.0, &other);
        assert!(cache.hunks[0][0].is_none());
        let mut with_emphasis = line.clone();
        with_emphasis.emphasis = std::iter::once(0..3).collect();
        let background = cache.line(0, 0, &with_emphasis, &font, &other).job.sections[0].format.background;
        assert_eq!(background, other.green.gamma_multiply(0.32));
        assert_eq!(before.color, c.text);

        // As a guard, another number of hunks resets it too.
        fill(&mut cache);
        cache.sync(1, &FileDiff::default(), 12.0, &c);
        assert!(cache.hunks.is_empty());
    }

    #[test]
    fn line_numbers_are_kept_as_strings() {
        let d = one_hunk(vec![Line { old_no: Some(12), new_no: None, ..plain_line("x") }]);
        let c = theme();
        let mut cache = LineCache::default();
        cache.sync(1, &d, 12.0, &c);
        let l = cache.line(0, 0, &d.hunks[0].lines[0], &mono(12.0), &c);
        assert_eq!((l.old_no.as_deref(), l.new_no.as_deref()), (Some("12"), None));
    }

    /// A frame's work for 60 lines on screen, built anew against kept in the cache:
    /// `cargo test --release diff_lines_measure -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn diff_lines_measure() {
        use std::hint::black_box;
        use std::time::Instant;

        let lines: Vec<Line> = (0..60u32)
            .map(|i| {
                let text = format!("    let total_{i:02} = items.iter().map(|item| item.size).sum::<usize>() + {i:02};");
                let at = |part: &str| {
                    let a = text.find(part).unwrap();
                    a..a + part.len()
                };
                let syntax = vec![
                    (at("let"), Token::Keyword),
                    (at("iter"), Token::Function),
                    (at("map"), Token::Function),
                    (at("sum"), Token::Function),
                    (at("usize"), Token::Type),
                ];
                let emphasis = std::iter::once(at("item.size")).collect();
                Line { kind: LineKind::Added, old_no: Some(1000 + i), new_no: Some(1000 + i), syntax, emphasis, ..plain_line(&text) }
            })
            .collect();
        let d = one_hunk(lines);
        let lines = &d.hunks[0].lines;
        // egui's own font: the app's aren't installed in a bare context.
        let (c, font) = (theme(), FontId::monospace(13.0));
        let mut cache = LineCache::default();
        cache.sync(1, &d, 13.0, &c);

        // What every frame did for each line before the cache.
        let old = |line: &Line| {
            black_box((line.old_no.map(|n| n.to_string()), line.new_no.map(|n| n.to_string())));
            code_job(line, &font, &c, Some(c.green), false)
        };
        let mut new = |k: usize| {
            let cached = cache.line(0, k, &lines[k], &font, &c);
            black_box((&cached.old_no, &cached.new_no));
            cached.job.clone()
        };
        for (k, line) in lines.iter().enumerate() {
            assert_eq!(new(k), old(line));
        }

        const FRAMES: u32 = 2000;
        let time = |frame: &mut dyn FnMut()| {
            let start = Instant::now();
            for _ in 0..FRAMES {
                frame();
            }
            start.elapsed().as_secs_f64() * 1e6 / f64::from(FRAMES)
        };
        let old_us = time(&mut || lines.iter().for_each(|line| drop(black_box(old(line)))));
        let new_us = time(&mut || (0..lines.len()).for_each(|k| drop(black_box(new(k)))));
        println!("jobs and numbers, per frame of 60 lines: old {old_us:.1} µs, new {new_us:.1} µs");

        // With egui's layout of each job (cached by egui after the first frame).
        let ctx = egui::Context::default();
        let full = |job: &mut dyn FnMut(usize) -> LayoutJob| {
            let mut total = 0.0;
            for _ in 0..FRAMES {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    let start = Instant::now();
                    for k in 0..lines.len() {
                        let job = job(k);
                        black_box(ctx.fonts_mut(|f| f.layout_job(job)));
                    }
                    total += start.elapsed().as_secs_f64() * 1e6;
                });
            }
            total / f64::from(FRAMES)
        };
        let old_us = full(&mut |k| old(&lines[k]));
        let new_us = full(&mut |k| new(k));
        println!("with layout_job, per frame of 60 lines: old {old_us:.1} µs, new {new_us:.1} µs");
    }
}
