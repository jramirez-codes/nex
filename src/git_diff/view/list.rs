//! The Changes pane's file list: Staged and Changes sections, one row per file. The rows are
//! laid out arithmetically (`layout`), so a frame only visits the rows on screen.

use std::sync::{Arc, Weak};

use egui::epaint::CornerRadius;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::git_diff::git::status::{Change, FileChange, Snapshot, Status};
use crate::git_diff::view::{Frame, LIST_PAD, ROW_H, SECTION_H, SIDE, change_color, counts_text};
use crate::git_diff::{Column, Filter, GitDiff, Sel};
use crate::ui::icons::file_icons::{file_glyph, paint_glyph};
use crate::ui::surfaces::paint;
use crate::ui::theme::{Theme, white_alpha};
use crate::ui::widgets::PaneFrame;

/// The corner radius of a row's highlight: the Files pane's rows'.
const ROW_RADIUS: f32 = 8.0;
/// How strong the selection's glass is while the keys drive the diff or another pane.
const UNFOCUSED: f32 = 0.4;
/// The tint (white, its alpha) that marks the selected row until the glass gets there, as the
/// Files pane's listing does it.
const ARRIVING: u8 = 26;

impl GitDiff {
    /// The sidebar: Staged and Changes sections, one row per file.
    pub(super) fn list(&mut self, f: &Frame, p: &Painter, area: Rect, snap: &Snapshot, corner_sw: u8, corner_se: u8) {
        let c = f.theme;
        let ui = f.ui;
        let ctx = ui.ctx();
        p.rect_filled(area, CornerRadius { nw: 0, ne: 0, sw: corner_sw, se: corner_se }, Color32::from_black_alpha(34));

        // Lay the rows out in content coordinates first, to keep the selection in view.
        let lay = layout(snap, self.filter, self.collapsed);
        let content_h = lay.content_h;
        let status = self.status.as_ref();
        let selected = self.selected.as_ref();
        let sel_y = self.view.sel_row.get(status, self.filter, self.collapsed, selected, || selected.and_then(|s| lay.find(s)));

        let reveal = std::mem::take(&mut self.reveal).then_some(sel_y).flatten().map(|sy| sy - LIST_PAD..sy + ROW_H + LIST_PAD);
        self.list_scroll.update(ui, area, content_h, reveal);
        let top = area.top() - self.list_scroll.pos;
        let clip = p.with_clip_rect(area.intersect(f.clip));

        // The selection highlight, gliding from row to row.
        let active = f.focused && self.focus == Column::List;
        if let Some(sy) = sel_y {
            let gy = self.view.sel.value(ctx, sy);
            let at = |y: f32| Rect::from_min_size(Pos2::new(area.left() + 6.0, top + y + 1.0), Vec2::new(area.width() - 12.0, ROW_H - 2.0));
            // Holding an arrow key moves the selection faster than the glass follows.
            let missing = ((gy - sy).abs() / (ROW_H - 2.0)).min(1.0);
            if missing > 0.0 {
                clip.rect_filled(at(sy), ROW_RADIUS, white_alpha(ARRIVING).gamma_multiply(missing));
            }
            // Glass captures and blurs what's behind it: not for a row scrolled out of the list.
            if at(gy).intersects(clip.clip_rect()) {
                let strength = if active { 1.0 } else { UNFOCUSED };
                paint::glass_highlight(&clip, at(gy), ROW_RADIUS, c.accent, strength);
            }
        }

        let mut clicked: Option<Sel> = None;
        let mut reveal = false;
        let mut toggle: Option<bool> = None;
        let hit = PaneFrame { clip: area.intersect(f.clip), ..**f };
        let row_rect = |y: f32, h: f32| Rect::from_min_size(Pos2::new(area.left(), top + y), Vec2::new(area.width(), h));
        // The visible part of the content, in content coordinates.
        let (lo, hi) = (area.top() - top, area.bottom() - top);
        for s in &lay.sections {
            if s.header_y + SECTION_H >= lo && s.header_y <= hi {
                let r = row_rect(s.header_y, SECTION_H);
                let resp = hit.interact(r, ("section", s.staged));
                let hovered = resp.as_ref().is_some_and(|r| r.hovered());
                if resp.is_some_and(|r| r.clicked()) {
                    toggle = Some(s.staged);
                }
                section_header(&clip, r, if s.staged { "STAGED" } else { "CHANGES" }, s.files.len(), s.collapsed, hovered, c);
            }
            for k in s.visible(lo, hi) {
                let file = &s.files[k];
                let r = row_rect(s.file_y(k), ROW_H);
                let is_sel = selected.is_some_and(|sel| sel.path == file.path && sel.staged == file.staged);
                let resp = hit.interact(r, ("row", s.row_index(k), &file.path, file.staged));
                let hovered = resp.as_ref().is_some_and(|r| r.hovered());
                if let Some(resp) = resp {
                    if resp.double_clicked() {
                        reveal = true;
                    }
                    if resp.clicked() {
                        clicked = Some(Sel::of(file));
                    }
                    if resp.hovered() {
                        resp.on_hover_text_at_pointer(format!("{} · {}", file.change.describe(), file.path));
                    }
                }
                if hovered && !is_sel {
                    clip.rect_filled(r.shrink2(Vec2::new(6.0, 1.0)), ROW_RADIUS, white_alpha(10));
                }
                file_row(&clip, r, file, is_sel, c);
            }
        }
        if let Some(staged) = toggle {
            self.toggle_section(staged);
        }
        if let Some(sel) = clicked {
            self.focus = Column::List;
            self.select(sel);
            if self.view.narrow {
                self.show_detail = true;
                self.focus = Column::Diff;
            }
        }
        if reveal {
            self.reveal_selected();
        }
        self.list_scroll.scrollbar(ui, p, area, f.id("list-bar"), content_h);
    }
}

/// What [`SelRow`]'s answer was worked out for: the status, the filter, the collapsed sections and the selection.
type SelRowKey = (Option<Weak<Status>>, Filter, [bool; 2], Option<Sel>);

/// Where the selected file's row is in the list, kept until the status, the selection, the filter or the
/// collapsed sections change (finding it means comparing paths).
///
/// The status is held weakly: that keeps its allocation, so a newer status can never land at the same address
/// and be taken for it, without keeping the old status itself alive.
#[derive(Default)]
pub(super) struct SelRow {
    key: Option<SelRowKey>,
    y: Option<f32>,
}

impl SelRow {
    /// The cached `y`, or `find()`'s answer stored under the new key. `status` is the status shown (a new
    /// status is a new `Arc`).
    pub(super) fn get(
        &mut self,
        status: Option<&Arc<Status>>,
        filter: Filter,
        collapsed: [bool; 2],
        selected: Option<&Sel>,
        find: impl FnOnce() -> Option<f32>,
    ) -> Option<f32> {
        if let Some((s, f, c, sel)) = &self.key
            && s.as_ref().map(Weak::as_ptr) == status.map(Arc::as_ptr)
            && *f == filter
            && *c == collapsed
            && sel.as_ref() == selected
        {
            return self.y;
        }
        self.y = find();
        self.key = Some((status.map(Arc::downgrade), filter, collapsed, selected.cloned()));
        self.y
    }
}

/// One section of the list: its header and, unless collapsed, its files.
struct Section<'a> {
    staged: bool,
    files: &'a [FileChange],
    collapsed: bool,
    /// The header's top, in content coordinates.
    header_y: f32,
    /// The header's index among the list's rows (headers and files alike); the files follow it.
    row: usize,
}

impl Section<'_> {
    /// The files that have a row: none when collapsed.
    fn shown(&self) -> usize {
        if self.collapsed { 0 } else { self.files.len() }
    }

    /// The top of the `k`-th file's row.
    fn file_y(&self, k: usize) -> f32 {
        self.header_y + SECTION_H + k as f32 * ROW_H
    }

    /// The `k`-th file's index among the list's rows.
    fn row_index(&self, k: usize) -> usize {
        self.row + 1 + k
    }

    /// The files whose rows intersect the content range `lo..=hi`.
    fn visible(&self, lo: f32, hi: f32) -> std::ops::Range<usize> {
        let n = self.shown();
        let first_y = self.file_y(0);
        let first = (((lo - first_y) / ROW_H - 1.0).ceil().max(0.0) as usize).min(n);
        let end = (((hi - first_y) / ROW_H).floor() + 1.0).max(0.0) as usize;
        first..end.min(n).max(first)
    }
}

/// The list's rows in content coordinates.
struct ListLayout<'a> {
    sections: Vec<Section<'a>>,
    content_h: f32,
}

impl ListLayout<'_> {
    /// The top of the row of the file `sel` names, if it has one (it doesn't in a collapsed section).
    fn find(&self, sel: &Sel) -> Option<f32> {
        self.sections.iter().filter(|s| s.staged == sel.staged && !s.collapsed).find_map(|s| {
            let k = s.files.iter().position(|f| f.path == sel.path && f.staged == sel.staged)?;
            Some(s.file_y(k))
        })
    }
}

/// Lay out the sections: a header, its files (unless collapsed) and a gap each, between the list's padding.
fn layout(snap: &Snapshot, filter: Filter, collapsed: [bool; 2]) -> ListLayout<'_> {
    let mut out = Vec::new();
    let mut y = LIST_PAD;
    let mut row = 0;
    for (staged, files) in sections(snap, filter) {
        let collapsed = collapsed[if staged { 0 } else { 1 }];
        let s = Section { staged, files, collapsed, header_y: y, row };
        y += SECTION_H + s.shown() as f32 * ROW_H + 8.0;
        row += 1 + s.shown();
        out.push(s);
    }
    ListLayout { sections: out, content_h: y + LIST_PAD }
}

pub(in crate::git_diff) fn sections(snap: &Snapshot, filter: Filter) -> Vec<(bool, &[FileChange])> {
    let mut out = Vec::new();
    if filter != Filter::Unstaged && !snap.staged.is_empty() {
        out.push((true, snap.staged.as_slice()));
    }
    if filter != Filter::Staged && !snap.unstaged.is_empty() {
        out.push((false, snap.unstaged.as_slice()));
    }
    out
}

/// "STAGED  3" with a disclosure chevron.
fn section_header(p: &Painter, r: Rect, label: &str, count: usize, collapsed: bool, hovered: bool, c: &Theme) {
    let cy = r.center().y + 2.0;
    let color = if hovered { c.text } else { c.text_dim };
    let x = r.left() + SIDE;
    let chev = Rect::from_center_size(Pos2::new(x + 4.0, cy), Vec2::splat(8.0));
    disclosure(p, chev, color, collapsed);
    let mut job = LayoutJob::default();
    job.append(label, 0.0, TextFormat { font_id: paint::bold(10.5), color, extra_letter_spacing: 0.8, ..Default::default() });
    let g = p.layout_job(job);
    p.galley(Pos2::new(x + 14.0, cy - g.size().y / 2.0), g, color);
    p.text(Pos2::new(r.right() - SIDE, cy), Align2::RIGHT_CENTER, count.to_string(), FontId::proportional(11.0), c.text_dim.gamma_multiply(0.8));
}

/// A small triangle-ish chevron: pointing down when open, right when collapsed.
fn disclosure(p: &Painter, r: Rect, color: Color32, collapsed: bool) {
    let s = Stroke::new(1.4_f32, color);
    let k = r.width() * 0.42;
    let m = r.center();
    let pts = if collapsed {
        vec![m + Vec2::new(-k * 0.45, -k), m + Vec2::new(k * 0.55, 0.0), m + Vec2::new(-k * 0.45, k)]
    } else {
        vec![m + Vec2::new(-k, -k * 0.45), m + Vec2::new(0.0, k * 0.55), m + Vec2::new(k, -k * 0.45)]
    };
    p.add(Shape::line(pts, s));
}

/// One file in the list: status badge, icon, name, folder, line counts.
fn file_row(p: &Painter, r: Rect, file: &FileChange, selected: bool, c: &Theme) {
    let cy = r.center().y;
    let mut x = r.left() + SIDE;
    let color = change_color(file.change, c);
    let badge = Rect::from_center_size(Pos2::new(x + 8.0, cy), Vec2::splat(16.0));
    p.rect_filled(badge, 5, color.gamma_multiply(0.17));
    p.text(badge.center() + Vec2::new(0.0, 0.5), Align2::CENTER_CENTER, file.change.letter(), paint::bold(10.0), color);
    x += 24.0;
    let (glyph, glyph_color) = file_glyph(file.name(), false).unwrap_or(('\u{f15b}', c.text_dim));
    paint_glyph(p, Pos2::new(x + 6.0, cy), 12.5, glyph, glyph_color);
    x += 20.0;

    let right = r.right() - SIDE;
    let counts_left = match file.counts {
        Some((a, d)) if a + d > 0 => counts_text(p, Pos2::new(right, cy), a, d, 10.5, c),
        Some(_) => right,
        None => {
            let g = p.layout_no_wrap("BIN".into(), FontId::proportional(9.5), c.text_dim);
            let at = Pos2::new(right - g.size().x, cy - g.size().y / 2.0);
            let w = g.size().x;
            p.galley(at, g, c.text_dim);
            right - w
        }
    };
    let room = (counts_left - 8.0 - x).max(0.0);
    let name_color = if selected { c.text_bright } else { c.text };
    let font = FontId::proportional(13.0);
    let name_w = p.layout_no_wrap(file.name().to_string(), font.clone(), name_color).size().x;
    let struck = file.change == Change::Deleted;
    paint::faded_text(p, Pos2::new(x, cy), file.name(), font, if struck { name_color.gamma_multiply(0.7) } else { name_color }, room, 18.0);
    if struck {
        let w = name_w.min(room);
        p.line_segment([Pos2::new(x, cy + 0.5), Pos2::new(x + w, cy + 0.5)], Stroke::new(1.0_f32, name_color.gamma_multiply(0.5)));
    }
    let folder = file.folder();
    if !folder.is_empty() && room - name_w > 28.0 {
        let fx = x + name_w + 7.0;
        let dim = if selected { c.text_dim } else { c.text_dim.gamma_multiply(0.85) };
        paint::faded_text(p, Pos2::new(fx, cy + 0.5), folder, FontId::proportional(11.0), dim, counts_left - 8.0 - fx, 18.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, staged: bool) -> FileChange {
        FileChange { path: path.into(), orig: None, change: Change::Modified, staged, counts: None }
    }

    fn snap(staged: usize, unstaged: usize) -> Snapshot {
        Snapshot {
            staged: (0..staged).map(|i| file(&format!("s{i}.rs"), true)).collect(),
            unstaged: (0..unstaged).map(|i| file(&format!("u{i}.rs"), false)).collect(),
            ..Snapshot::default()
        }
    }

    /// A row of the old layout: the file (none for a header), its top and height.
    type OldRow<'a> = (Option<&'a FileChange>, f32, f32);

    /// The old layout: every row (header or file) with its top and height.
    fn old_rows(snap: &Snapshot, filter: Filter, collapsed: [bool; 2]) -> (Vec<OldRow<'_>>, f32) {
        let mut rows = Vec::new();
        let mut y = LIST_PAD;
        for (staged, files) in sections(snap, filter) {
            rows.push((None, y, SECTION_H));
            y += SECTION_H;
            if !collapsed[if staged { 0 } else { 1 }] {
                for file in files {
                    rows.push((Some(file), y, ROW_H));
                    y += ROW_H;
                }
            }
            y += 8.0;
        }
        (rows, y + LIST_PAD)
    }

    #[test]
    fn rows_are_laid_out_like_before() {
        let snap = snap(2, 3);
        let lay = layout(&snap, Filter::All, [false, false]);
        let (rows, content_h) = old_rows(&snap, Filter::All, [false, false]);
        assert_eq!(lay.content_h, content_h);
        assert_eq!(lay.sections.len(), 2);
        let mut i = 0;
        for s in &lay.sections {
            assert_eq!(rows[i].1, s.header_y);
            i += 1;
            for k in 0..s.files.len() {
                assert_eq!(rows[i].1, s.file_y(k));
                assert_eq!(rows[i].0.map(|f| &f.path), Some(&s.files[k].path));
                i += 1;
            }
        }
        assert_eq!(i, rows.len());
    }

    #[test]
    fn collapsed_and_filtered_sections() {
        let snap = snap(2, 3);
        let lay = layout(&snap, Filter::All, [true, false]);
        let (rows, content_h) = old_rows(&snap, Filter::All, [true, false]);
        assert_eq!(lay.content_h, content_h);
        // The collapsed staged section keeps its header, and the next one follows right after.
        assert_eq!(lay.sections[0].shown(), 0);
        assert_eq!(lay.sections[0].header_y, LIST_PAD);
        assert_eq!(lay.sections[1].header_y, LIST_PAD + SECTION_H + 8.0);
        assert_eq!(lay.sections[1].header_y, rows[1].1);
        assert_eq!(lay.sections[1].row, 1);

        let only = layout(&snap, Filter::Staged, [false, false]);
        assert_eq!(only.sections.len(), 1);
        assert!(only.sections[0].staged);
        let only = layout(&snap, Filter::Unstaged, [false, false]);
        assert_eq!(only.sections.len(), 1);
        assert!(!only.sections[0].staged);

        let unstaged_only = Snapshot { unstaged: snap.unstaged.clone(), ..Snapshot::default() };
        let none = layout(&unstaged_only, Filter::All, [false, false]);
        assert_eq!(none.sections.len(), 1);
        let nothing = Snapshot::default();
        let empty = layout(&nothing, Filter::All, [false, false]);
        assert!(empty.sections.is_empty());
        assert_eq!(empty.content_h, LIST_PAD * 2.0);
    }

    #[test]
    fn row_indices_match_the_old_ids() {
        let snap = snap(2, 3);
        let lay = layout(&snap, Filter::All, [false, false]);
        let (rows, _) = old_rows(&snap, Filter::All, [false, false]);
        let s = &lay.sections[1];
        for k in 0..3 {
            let at = rows.iter().position(|(f, ..)| f.is_some_and(|f| f.path == s.files[k].path && f.staged == s.files[k].staged));
            assert_eq!(Some(s.row_index(k)), at);
        }
        assert_eq!(lay.sections[0].row, 0);
        assert_eq!(s.row, 3, "a header row sits before each section's files");
        assert_eq!(rows[s.row].0, None);
    }

    #[test]
    fn visible_range_skips_offscreen_rows() {
        let snap = snap(0, 10_000);
        let lay = layout(&snap, Filter::All, [false, false]);
        let s = &lay.sections[0];
        for scroll in [0.0_f32, 1.0, 140_000.5, 140_013.0, lay.content_h - 300.0] {
            let (lo, hi) = (scroll, scroll + 300.0);
            let r = s.visible(lo, hi);
            let expected: Vec<usize> = (0..s.files.len()).filter(|&k| s.file_y(k) + ROW_H >= lo && s.file_y(k) <= hi).collect();
            assert_eq!(r.clone().collect::<Vec<_>>(), expected, "scroll {scroll}");
            assert!(r.len() <= 13, "only a handful of rows: {}", r.len());
        }
        // Scrolled to the middle: the first row is cut by the top edge, the last by the bottom edge.
        let (lo, hi) = (140_010.0, 140_310.0);
        let r = s.visible(lo, hi);
        assert!(s.file_y(r.start) < lo && s.file_y(r.start) + ROW_H > lo);
        assert!(s.file_y(r.end - 1) < hi && s.file_y(r.end - 1) + ROW_H > hi);
        // Above or below everything: nothing.
        assert!(s.visible(-500.0, -10.0).is_empty());
        assert!(s.visible(lay.content_h + 10.0, lay.content_h + 300.0).is_empty());
    }

    #[test]
    fn selected_row_is_cached() {
        let mut cache = SelRow::default();
        let calls = std::cell::Cell::new(0);
        let a = Sel { path: "a.rs".into(), staged: false };
        let b = Sel { path: "b.rs".into(), staged: false };
        let (one, two) = (Arc::new(Status::NotRepo), Arc::new(Status::NotRepo));
        let get = |cache: &mut SelRow, status: &Arc<Status>, filter: Filter, collapsed: [bool; 2], sel: Option<&Sel>| {
            cache.get(Some(status), filter, collapsed, sel, || {
                calls.set(calls.get() + 1);
                sel.map(|_| 42.0)
            })
        };
        assert_eq!(get(&mut cache, &one, Filter::All, [false; 2], Some(&a)), Some(42.0));
        assert_eq!(get(&mut cache, &one, Filter::All, [false; 2], Some(&a)), Some(42.0));
        assert_eq!(calls.get(), 1);
        get(&mut cache, &one, Filter::All, [false; 2], Some(&b));
        assert_eq!(calls.get(), 2);
        get(&mut cache, &one, Filter::Staged, [false; 2], Some(&b));
        assert_eq!(calls.get(), 3);
        get(&mut cache, &one, Filter::Staged, [true, false], Some(&b));
        assert_eq!(calls.get(), 4);
        get(&mut cache, &two, Filter::Staged, [true, false], Some(&b));
        assert_eq!(calls.get(), 5);
        assert_eq!(get(&mut cache, &two, Filter::Staged, [true, false], None), None);
        assert_eq!(calls.get(), 6);
        assert_eq!(get(&mut cache, &two, Filter::Staged, [true, false], None), None);
        assert_eq!(calls.get(), 6, "no selection stays cached");
    }

    #[test]
    fn selection_found_by_path_and_side() {
        let snap = Snapshot {
            staged: vec![file("a.rs", true), file("b.rs", true)],
            unstaged: vec![file("a.rs", false), file("c.rs", false)],
            ..Snapshot::default()
        };
        let lay = layout(&snap, Filter::All, [false, false]);
        let staged = Sel { path: "a.rs".into(), staged: true };
        let unstaged = Sel { path: "a.rs".into(), staged: false };
        assert_eq!(lay.find(&staged), Some(lay.sections[0].file_y(0)));
        assert_eq!(lay.find(&unstaged), Some(lay.sections[1].file_y(0)));
        assert_eq!(lay.find(&Sel { path: "b.rs".into(), staged: false }), None);
        let lay = layout(&snap, Filter::All, [true, false]);
        assert_eq!(lay.find(&staged), None, "a collapsed section has no rows");
        assert_eq!(lay.find(&unstaged), Some(lay.sections[1].file_y(0)));
    }
}
