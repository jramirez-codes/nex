//! What's in the listing: the visible rows (or tiles) with their backgrounds, the rename field
//! on top of the item being renamed, and the message shown instead of an empty listing.

use std::path::PathBuf;

use egui::{Align2, FontId, Rect, Vec2};

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::fs::transfer::Clip;
use crate::file_explorer::view::Frame;
use crate::file_explorer::view::items::{ItemState, Layout, name_rect, paint_row, paint_tile};
use crate::ui::theme::ERROR;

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
        for i in (first_row * layout.cols)..((last_row * layout.cols).min(len)) {
            let r = layout.item_rect(i, self.scroll.pos);
            let e = &self.entries[i];
            let hide_name = renaming.as_ref() == Some(&e.path);
            if hide_name {
                rename_at = Some(r);
            }
            let state = ItemState {
                marked: self.marked.contains(&e.path),
                cursor: self.marked.is_empty() && !self.selecting && !self.touch && i == self.selected,
                hovered: hover == Some(i),
                drop: drop_target == Some(&e.path),
                dimmed: cut_paths.contains(&e.path),
                selecting: self.selecting,
                in_home,
                hide_name,
            };
            match self.view {
                View::List => paint_row(&clip_p, r, e, &state, c, &f.s),
                View::Grid => paint_tile(&clip_p, r, e, &state, c, &f.s),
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
}
