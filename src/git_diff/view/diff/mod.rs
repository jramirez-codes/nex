//! The Changes pane's diff column: the selected file's header and its hunks, syntax
//! colored.
//!
//! The header is a pill of Liquid Glass floating over the diff, which scrolls under it. The
//! diff's lines and hunk cards stay plain.
//!
//! Start here, at `GitDiff::diff_column`: it draws the column and places the hunks.
//!
//! - `cards`: the frames around the lines (hunk cards, the added/removed share bar)
//! - `lines`: drawing a hunk's lines, their syntax colors and the cache of built lines
//! - `tests`: the line jobs and their cache

mod cards;
mod lines;
#[cfg(test)]
mod tests;

pub(super) use lines::LineCache;
pub(crate) use lines::token_color;

use std::sync::Arc;

use egui::epaint::Shadow;
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2};
use egui_glass::Material;

use crate::git_diff::git::diff::{FileDiff, Hunk};
use crate::git_diff::git::status::{FileChange, Snapshot};
use crate::git_diff::view::{
    FILE_HEADER_H, Frame, Glyph, HUNK_CAPTION_H, HUNK_GAP, HUNK_PAD_BOTTOM, SIDE, change_color, counts_text, message, mono, opaque,
};
use crate::git_diff::{Column, GitDiff, Sel};
use crate::ui::icons::file_icons::{file_glyph, paint_glyph};
use crate::ui::theme::{HOVER, Theme, white_alpha};
use crate::ui::widgets::{HoverShape, IconButton};
use crate::ui::{icons, surfaces::paint};
use cards::{hunk_card, share_bar};
use lines::{LinesCtx, hunk_lines};

/// The gap between the floating header and the column's top and sides.
const HEADER_MARGIN: Vec2 = Vec2::new(8.0, 6.0);
/// The floating header's corner radius.
const HEADER_RADIUS: u8 = 12;
/// How strongly the header's glass is tinted with the card's color, of 255.
const HEADER_TINT: u8 = 225;
/// The least room, from the header's icon to its change badge, that the badge shows with.
const BADGE_ROOM: f32 = 104.0;
/// The added/removed share bar in the header.
const SHARE_BAR: Vec2 = Vec2::new(44.0, 5.0);
/// The width over which a name or folder too long for the header fades out.
const TITLE_FADE: f32 = 20.0;
/// The room under the last hunk for the "cut off" note, and where its middle sits above
/// the content's end.
const TRUNCATED_NOTE_H: f32 = 40.0;
const TRUNCATED_NOTE_RISE: f32 = 30.0;

impl GitDiff {
    /// The selected file's header and diff.
    pub(super) fn diff_column(&mut self, f: &Frame, p: &Painter, area: Rect, snap: &Snapshot, back: bool) {
        let c = f.theme;
        let Some(file) = self.selected.as_ref().and_then(|s| crate::git_diff::find(snap, s)).cloned() else {
            message(p, area, c, Glyph::File, "No File Selected", "");
            return;
        };
        self.diff_or_status(f, p, area, &file);

        // The header floats on top: the glass after the diff, its contents after the glass.
        let header = header_rect(area);
        header_surface(p, header, c);
        let mut x = header.left() + SIDE;
        let cy = header.center().y;
        if back {
            x = self.back_button(f, p, x, cy);
        }
        let right = header_changes(p, header, x, &file, c);
        header_title(p, x, right, cy, &file, c);
    }

    /// The file's diff, or why there isn't one to show (yet).
    fn diff_or_status(&mut self, f: &Frame, p: &Painter, area: Rect, file: &FileChange) {
        let c = f.theme;
        let diff = self.diff.as_ref().filter(|(s, _)| *s == Sel::of(file)).map(|(_, d)| Arc::clone(d));
        if let Some(arc) = &diff
            && let Ok(d) = arc.as_ref()
        {
            self.diff_body(f, p, area, d, Arc::as_ptr(arc) as usize, self.diff_gen);
        } else {
            self.view.hunk_tops.clear();
            match diff.as_deref() {
                Some(Err(e)) => message(p, below_header(area), c, Glyph::Warning, "Couldn't Load the Diff", e),
                _ => {
                    // Usually only a frame or two; a spinner only if it takes a while.
                    if self.diff_job.running() {
                        f.ui.ctx().request_repaint();
                    }
                }
            }
        }
    }

    /// The narrow screen's way back to the file list, at `x`; returns where the header goes on.
    fn back_button(&mut self, f: &Frame, p: &Painter, x: f32, cy: f32) -> f32 {
        let c = f.theme;
        let r = Rect::from_center_size(Pos2::new(x + 10.0, cy), Vec2::splat(28.0));
        if IconButton::new(r, f.id("back"), c.text_dim, c.text_bright)
            .icon_rect(r.shrink(8.0))
            .hover(HoverShape::Rounded(8), HOVER)
            .tooltip("Back to Changes  (Esc)")
            .show(f.ui, p, icons::icon_chevron_left)
        {
            self.show_detail = false;
            self.focus = Column::List;
        }
        r.right() + 6.0
    }

    /// Hunk cards, only the visible lines laid out.
    /// `key` identifies the diff, to remember its widest line; `diff_gen` to keep its lines.
    fn diff_body(&mut self, f: &Frame, p: &Painter, view: Rect, d: &FileDiff, key: usize, diff_gen: u64) {
        let c = f.theme;
        let ui = f.ui;
        let fade = self.view.fade.value(ui.ctx(), 1.0);
        let mut p = p.with_clip_rect(view.intersect(f.clip));
        p.multiply_opacity(fade);

        let below = below_header(view);
        if d.binary {
            message(&p, below, c, Glyph::File, "Binary File", "Its contents can't be shown as text.");
            return;
        }
        if d.hunks.is_empty() {
            message(&p, below, c, Glyph::File, "No Content Changes", "Only the file's mode or name changed.");
            return;
        }
        self.view.lines.sync(diff_gen, d, f.code, c);

        let l = self.diff_layout(f, &p, view, d, key);
        let cx = LinesCtx { p: &p, view, layout: &l, theme: c };
        for (h_index, (h, &top)) in d.hunks.iter().zip(&l.tops).enumerate() {
            let card_top = l.origin + top;
            let card = Rect::from_min_max(Pos2::new(l.card_x0, card_top), Pos2::new(l.card_x1, card_top + l.card_height(h)));
            if card.bottom() < view.top() || card.top() > view.bottom() {
                continue;
            }
            hunk_card(&p, card, h, c);
            hunk_lines(&cx, card, h, h_index, &mut self.view.lines);
        }
        if d.truncated {
            let y = l.origin + l.content_h - TRUNCATED_NOTE_RISE;
            p.text(
                Pos2::new(view.center().x, y),
                Align2::CENTER_CENTER,
                format!("Diff cut off after {} lines", d.line_count()),
                FontId::proportional(12.0),
                c.text_dim,
            );
        }
        // The track starts under the header, with the same range as the whole view's.
        self.diff_scroll.scrollbar(ui, &p, below, f.id("diff-bar"), l.content_h - FILE_HEADER_H);
    }

    /// Measure the diff, place its hunk cards and apply this frame's scrolling (the wheel,
    /// keys (eased), a finger), leaving what `ViewState` keeps of it up to date.
    fn diff_layout(&mut self, f: &Frame, p: &Painter, view: Rect, d: &FileDiff, key: usize) -> DiffLayout {
        let ui = f.ui;
        let size = f.code;
        let code = mono(size);
        let small = mono((size - 1.5).max(7.0));
        let line_h = (size * 1.6).round();
        let char_w = p.layout_no_wrap("0".into(), code.clone(), f.theme.text).size().x;
        let num_w = p.layout_no_wrap("0".into(), small.clone(), f.theme.text).size().x;
        self.view.line_height = line_h;
        self.view.diff_view_height = (view.height() - FILE_HEADER_H).max(0.0);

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
        // The view's top part is under the header, so they start below it.
        let mut y = FILE_HEADER_H;
        for h in &d.hunks {
            y += HUNK_GAP;
            l.tops.push(y);
            y += l.card_height(h);
        }
        l.content_h = y + HUNK_GAP + if d.truncated { TRUNCATED_NOTE_H } else { 0.0 };
        self.view.hunk_tops.clear();
        self.view.hunk_tops.extend(l.tops.iter().map(|t| t - HUNK_GAP - FILE_HEADER_H));

        // Scrolling: sideways with the wheel here; the rest is the ScrollView's.
        if ui.rect_contains_pointer(view) && !ui.input(|i| i.modifiers.command) {
            let dx = ui.input(|i| i.smooth_scroll_delta.x);
            if dx != 0.0 {
                self.diff_scroll_x -= dx;
                self.diff_scroll.active_at = ui.input(|i| i.time);
            }
        }
        self.diff_scroll.update(ui, view, l.content_h, None);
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
        let first_visible = l.tops.iter().zip(&d.hunks).position(|(&t, h)| l.origin + t + l.card_height(h) >= view.top() + FILE_HEADER_H);
        self.color_focus.store(first_visible.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
        l
    }
}

/// Where the header floats, in the diff column `area`.
pub(super) fn header_rect(area: Rect) -> Rect {
    Rect::from_min_max(area.min + HEADER_MARGIN, Pos2::new(area.right() - HEADER_MARGIN.x, area.top() + FILE_HEADER_H - 2.0))
}

/// The header's glass: the Files pane's action bar's, tinted with the card's color and without
/// its own glow, so that it is as dark as the card. It is the same over every backdrop (a pill is
/// lighter over a solid one or one the OS blurs), so the badge and the red and green counts stay
/// readable over whatever scrolls under them.
pub(super) fn header_material(c: &Theme) -> Material {
    let [r, g, b, _] = opaque(c.card).to_array();
    let tint = Color32::from_rgba_unmultiplied(r, g, b, HEADER_TINT);
    Material { body: 0.0, glow: 0.0, highlight_height: 0.3, ..Material::CONTROL.tinted(tint) }
}

/// The header's glass ([`header_material`]). Where glass can't draw, the card's color, opaque: the
/// flat pill's lighter grey would dim the badge and the counts.
fn header_surface(p: &Painter, r: Rect, c: &Theme) {
    if egui_glass::is_active(p.ctx()) {
        egui_glass::paint(p, r, f32::from(HEADER_RADIUS), &header_material(c));
        return;
    }
    let shadow = Shadow { offset: [0, 2], blur: 8, spread: 0, color: Color32::from_black_alpha(90) };
    p.add(shadow.as_shape(r, HEADER_RADIUS));
    p.rect_filled(r, HEADER_RADIUS, opaque(c.card));
    p.rect_stroke(r, HEADER_RADIUS, Stroke::new(1.0_f32, white_alpha(24)), StrokeKind::Inside);
}

/// The part of the diff column `area` that the header doesn't take.
fn below_header(area: Rect) -> Rect {
    area.with_min_y(area.top() + FILE_HEADER_H)
}

/// The header's right side: the change kind and the line counts with their share bar.
/// Returns where the file's name and folder, starting at `x`, have to end.
fn header_changes(p: &Painter, header: Rect, x: f32, file: &FileChange, c: &Theme) -> f32 {
    let cy = header.center().y;
    let mut right = header.right() - SIDE;
    if let Some((added, removed)) = file.counts {
        let bar = Rect::from_min_size(Pos2::new(right - SHARE_BAR.x, cy - SHARE_BAR.y / 2.0), SHARE_BAR);
        share_bar(p, bar, added, removed, c);
        right = bar.left() - 10.0;
        right = counts_text(p, Pos2::new(right, cy), added, removed, 11.5, c) - 10.0;
    }
    let color = change_color(file.change, c);
    let kind = p.layout_no_wrap(file.change.describe().to_string(), FontId::proportional(11.0), color);
    let pill = Rect::from_min_size(Pos2::new(right - kind.size().x - 16.0, cy - 10.0), Vec2::new(kind.size().x + 16.0, 20.0));
    if pill.left() > x + BADGE_ROOM {
        p.rect_filled(pill, 10, color.gamma_multiply(0.14));
        p.galley(Pos2::new(pill.left() + 8.0, cy - kind.size().y / 2.0), kind, color);
        right = pill.left() - 12.0;
    }
    right
}

/// The header's left side, from `x` to `right`: icon, name, folder.
fn header_title(p: &Painter, mut x: f32, right: f32, cy: f32, file: &FileChange, c: &Theme) {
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
        paint::faded_text(p, Pos2::new(x, cy), &name, name_font, c.text_bright, room, TITLE_FADE);
    }
    let folder = file.folder();
    if !folder.is_empty() && room - name_w > 40.0 {
        let fx = x + name_w + 10.0;
        paint::faded_text(p, Pos2::new(fx, cy + 0.5), folder, FontId::proportional(12.0), c.text_dim, right - fx, TITLE_FADE);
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
