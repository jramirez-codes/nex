//! What's in the listing: the visible rows (or tiles) with their backgrounds, the rename field
//! on top of the item being renamed, and the message shown instead of an empty listing.

use std::path::PathBuf;

use egui::{Align2, Color32, FontId, Painter, Rect, Vec2};

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::fs::transfer::Clip;
use crate::file_explorer::view::glide::Selected;
use crate::file_explorer::view::items::{ItemState, Layout, background_rect, item_background, name_rect, paint_row, paint_tile};
use crate::file_explorer::view::{Frame, glass};
use crate::ui::motion::glide::animations;
use crate::ui::theme::ERROR;

/// The white's alpha of the soft tint that marks the selected item until its glass is there.
pub(in crate::file_explorer) const CURSOR_TINT: u8 = 26;

impl FileExplorer {
    /// The visible rows (or tiles), the rename field, and an error or "Empty folder" message.
    pub(super) fn paint_items(&mut self, f: &Frame, layout: &Layout, list: Rect, drop_target: Option<&PathBuf>, clip: Option<&Clip>) {
        let (painter, c) = (f.painter, f.c);
        let len = self.entries.len();
        let message = FontId::proportional(12.5);
        if let Some(err) = &self.error {
            painter.text(list.center_top() + Vec2::new(0.0, 24.0), Align2::CENTER_CENTER, err, message, ERROR);
        } else if len == 0 {
            if let Some(wait) = self.loading_text_in() {
                // A quick read shouldn't flash "Loading…": say nothing until it is due.
                f.ui.ctx().request_repaint_after(wait);
            } else {
                let text = if self.loading() { "Loading…" } else { "Empty folder" };
                painter.text(list.center_top() + Vec2::new(0.0, 24.0), Align2::CENTER_CENTER, text, message, c.text_dim);
            }
        }

        let clip_p = painter.with_clip_rect(list);
        let hover =
            f.input.pos.filter(|_| !self.touch && f.drag.is_none() && f.ui.rect_contains_pointer(list)).and_then(|p| self.item_under(layout, p));
        let first_row = (self.scroll.pos / layout.item.y).floor() as usize;
        let last_row = ((self.scroll.pos + list.height()) / layout.item.y).ceil() as usize;
        let cut_paths: &[PathBuf] = clip.filter(|c| c.cut).map(|c| c.paths.as_slice()).unwrap_or(&[]);
        let in_home = self.home().is_some_and(|h| h == self.dir);
        let renaming = self.rename.as_ref().map(|r| r.path.clone());
        let mut rename_at = None;
        self.paint_selection(f, layout, &clip_p, drop_target);
        let several = self.marked.len() > 1;
        let visible: Vec<(usize, Rect, ItemState)> = ((first_row * layout.cols)..((last_row * layout.cols).min(len)))
            .map(|i| {
                let r = layout.item_rect(i, self.scroll.pos);
                let e = &self.entries[i];
                let hide_name = renaming.as_ref() == Some(&e.path);
                if hide_name {
                    rename_at = Some(r);
                }
                let marked = self.marked.contains(&e.path);
                let state = ItemState {
                    marked,
                    glass: several && marked,
                    cursor: self.marked.is_empty() && !self.selecting && !self.touch && i == self.selected,
                    hovered: hover == Some(i),
                    drop: drop_target == Some(&e.path),
                    dimmed: cut_paths.contains(&e.path),
                    selecting: self.selecting,
                    in_home,
                    hide_name,
                };
                (i, r, state)
            })
            .collect();
        // Every background goes first, so glass is under all the names and icons.
        let look = glass::still_look(visible.iter().map(|(_, _, state)| state));
        for (_, r, state) in &visible {
            item_background(&clip_p, background_rect(self.view, *r, &f.s), state, c.accent, look);
        }
        for (i, r, state) in &visible {
            let e = &self.entries[*i];
            match self.view {
                View::List => paint_row(&clip_p, *r, e, state, c, &f.s),
                View::Grid => paint_tile(&clip_p, *r, e, state, c, &f.s),
            }
        }
        self.rename_rect = None;
        if let (Some(item), Some(rename)) = (rename_at, self.rename.as_mut()) {
            let field = name_rect(self.view, item, &f.s, self.selecting);
            let font = FontId::proportional(f.s.font - if self.view == View::Grid { 1.0 } else { 0.0 });
            rename.field.paint(&clip_p, field, font, c);
            self.rename_rect = Some(field);
        }
    }

    /// The glass gliding to the one selected item, and the soft tint that marks the item until
    /// the glass is there.
    fn paint_selection(&mut self, f: &Frame, layout: &Layout, p: &Painter, drop_target: Option<&PathBuf>) {
        let origin = layout.list.min.to_vec2();
        let at = |i| background_rect(self.view, layout.item_rect(i, 0.0), &f.s).translate(-origin);
        let one = |i: usize| self.entries.get(i).map_or(Selected::Nothing, |e| Selected::One(&e.path, at(i)));
        let selected = match self.marked.len() {
            0 if !self.selecting && !self.touch => one(self.selected),
            0 => Selected::Nothing,
            1 => self.entries.iter().position(|e| self.marked.contains(&e.path)).map_or(Selected::Nothing, one),
            _ => Selected::Many,
        };
        let ctx = f.ui.ctx();
        let now = f.ui.input(|i| i.time);
        let glass = self.selection_glass.update(&self.dir, selected, now, animations(ctx));
        if self.selection_glass.moving(now) {
            ctx.request_repaint();
        }
        let on_screen = |r: Rect| r.translate(origin - Vec2::new(0.0, self.scroll.pos));
        if let Selected::One(path, r) = selected {
            // The glass of a drop takes the place of the selection's.
            if drop_target.is_some_and(|d| d == path) {
                return;
            }
            // Holding an arrow key moves the selection faster than the glass follows.
            let tint = Color32::from_white_alpha(CURSOR_TINT).gamma_multiply(self.selection_glass.missing(now));
            if tint != Color32::TRANSPARENT {
                p.rect_filled(on_screen(r), glass::ITEM_RADIUS, tint);
            }
        }
        if let Some((r, strength)) = glass {
            glass::highlight(p, on_screen(r), glass::ITEM_RADIUS, f.c.accent, strength);
        }
    }
}
