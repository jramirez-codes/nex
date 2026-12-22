//! Drawing an explorer pane. `path_bar.rs` draws the top bar (Back / Forward / Up,
//! breadcrumbs or the location field, the view controls); this file handles the listing's
//! scrolling and drops, and draws the type-to-find pill; `listing.rs` draws what's in the
//! listing (its rows, tiles and the drag ghost are in `items.rs`), on the selection's glass
//! (`glide.rs` moves it; `glass.rs` has all the pane's glass); `menu.rs` is the right-click
//! menu (`glass_menu.rs` draws its rows); `action_bar.rs` the bottom bar with job progress and
//! the delete confirmation; and `properties.rs` the Properties dialog.

pub(super) mod action_bar;
mod glass;
mod glass_menu;
pub(super) mod glide;
pub(super) mod items;
pub(super) mod listing;
mod menu;
mod path_bar;
pub(super) mod properties;

use std::path::PathBuf;

use egui::{DragAndDrop, FontId, Id, Painter, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::pane::PaneId;
use crate::platform::SHORTCUTS;
use crate::ui::icons::file_icons::paint_glyph;
use crate::ui::theme::{ERROR, Theme};
use crate::ui::widgets::scrollbar_held;

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::fs::transfer::{Clip, Op, clipboard};
use crate::file_explorer::input::{Command, ExplorerDrag, PointerInput};
use crate::file_explorer::view::action_bar::bar_covers;
use crate::file_explorer::view::items::{Layout, Sizes, sizes};

/// The magnifier drawn in the type-to-find pill.
const FIND_GLYPH: char = '\u{f0349}';

/// The listing's scrollbar in `pane`.
fn scrollbar_id(pane: PaneId) -> Id {
    Id::new(("files-scrollbar", pane))
}

/// What's being drawn this frame, shared by the parts of `paint`.
struct Frame<'a> {
    ui: &'a Ui,
    painter: &'a Painter,
    pane: PaneId,
    c: &'a Theme,
    s: Sizes,
    input: PointerInput,
    /// Files being dragged out of an explorer (this one or another), if any.
    drag: Option<std::sync::Arc<ExplorerDrag>>,
    commands: Vec<Command>,
}

impl FileExplorer {
    /// Draw the path bar, listing and action bar in `rect`, handling clicks, touch gestures,
    /// scrolling and drops.
    pub fn paint(&mut self, ui: &Ui, painter: &Painter, rect: Rect, pane: PaneId, c: &Theme) {
        let ctx = ui.ctx().clone();
        // Before polling: see `start_listing`.
        let _ = self.repaint.set(ctx.clone());
        self.poll_listing();
        self.poll_jobs(&ctx);
        self.expire_find(&ctx);
        let input = PointerInput::read(ui, &mut self.last_pos);
        let mut f = Frame {
            ui,
            painter,
            pane,
            c,
            s: sizes(self.touch, self.zoom),
            input,
            drag: DragAndDrop::payload::<ExplorerDrag>(&ctx),
            commands: Vec::new(),
        };

        // A mouse's side buttons go Back and Forward.
        if ui.rect_contains_pointer(rect) && !self.modal_open() {
            let (back, forward) = ui.input(|i| (i.pointer.button_pressed(PointerButton::Extra1), i.pointer.button_pressed(PointerButton::Extra2)));
            if back {
                f.commands.push(Command::Back);
            } else if forward {
                f.commands.push(Command::Forward);
            }
        }

        let (bar, bar_drop) = self.path_bar(&mut f, rect);
        let clip = clipboard();
        let actions = self.action_bar_area(&mut f, rect, clip.as_deref());
        // The listing runs under the floating action bar; `inset` is how much of its bottom
        // the bar takes, so that the last rows can scroll clear of it.
        let inset = actions.as_ref().map_or(0.0, |a| rect.bottom() - a.rect.top() + 4.0);
        let list = Rect::from_min_max(Pos2::new(rect.left(), bar.bottom() + 4.0), rect.max);
        if list.is_positive() {
            self.listing(&mut f, list, inset, bar_drop, clip.as_deref());
        }
        if let Some(actions) = actions {
            self.action_bar(&mut f, &actions, clip.as_deref());
        }
        let commands = std::mem::take(&mut f.commands);
        self.apply(&ctx, commands);
        self.delete_dialog(&ctx, pane, c);
        self.properties_dialog(&ctx, pane, c);
    }

    /// The listing: pointer gestures, scrolling, drops, items and the right-click menu.
    fn listing(&mut self, f: &mut Frame, list: Rect, inset: f32, bar_drop: Option<PathBuf>, clip: Option<&Clip>) {
        let layout = self.update_layout(&f.s, list, inset);
        self.apply_zoom_anchor(&layout);
        let resp = f.ui.interact(list, Id::new(("files-list", f.pane)), Sense::click_and_drag());
        // The scrollbar's thumb lies over the items: while the mouse holds it, the press isn't
        // one on them, and the listing scrolls by the thumb alone.
        if scrollbar_held(f.ui, scrollbar_id(f.pane)) {
            self.press = None;
            self.scroll.pan.ignore();
        } else {
            self.track_press(f.ui.ctx(), &f.input, &layout, list, f.ui.layer_id());
        }
        if resp.secondary_clicked() {
            let item = f.input.pos.and_then(|p| self.item_under(&layout, p));
            self.right_click_select(item);
            // Look up "Open With" apps while the menu opens (this machine's apps open only
            // this machine's files).
            if let [one] = self.targets().as_slice()
                && !self.backend.machine().is_remote()
                && self.menu_on_item
                && !one.is_dir()
            {
                let one = one.clone();
                self.load_open_with(f.ui.ctx(), one);
            }
        }
        self.update_scroll(f.ui, &layout, list, inset);

        // Files dragged in from other applications land where `drop_external` puts them: the
        // folder under the pointer, else this one.
        let os_hover = f.ui.input(|i| !i.raw.hovered_files.is_empty()) && f.ui.rect_contains_pointer(list);
        let os_target = os_hover.then(|| f.input.pos.and_then(|p| self.folder_at(p, &[])).unwrap_or_else(|| self.dir.clone()));
        let drop_target = self.handle_drop(f, list, bar_drop).or(os_target);
        if drop_target.as_ref() == Some(&self.dir) {
            f.painter.rect_filled(list, 8, f.c.accent.gamma_multiply(0.06));
            f.painter.rect_stroke(list.shrink(1.0), 8, Stroke::new(1.5_f32, f.c.accent.gamma_multiply(0.7)), StrokeKind::Inside);
        }

        self.paint_items(f, &layout, list, drop_target.as_ref(), clip);
        // The scrollbar ends above the action bar, which would hide its thumb at the end.
        let track = list.with_max_y(list.bottom() - inset);
        let content_h = layout.rows(self.entries.len()) as f32 * layout.item.y;
        self.scroll.scrollbar(f.ui, f.painter, track, scrollbar_id(f.pane), content_h);
        self.find_pill(f, list, inset);
        self.context_menu(&resp, clip.is_some(), f.c, &mut f.commands);
    }

    /// Lay items out for `list`, remembering the layout for hit tests and keyboard paging.
    fn update_layout(&mut self, s: &Sizes, list: Rect, inset: f32) -> Layout {
        let layout = match self.view {
            View::List => Layout { list, cols: 1, item: Vec2::new(list.width(), s.row) },
            View::Grid => {
                let cols = ((list.width() / s.tile.x).floor() as usize).max(1);
                Layout { list, cols, item: Vec2::new(list.width() / cols as f32, s.tile.y) }
            }
        };
        self.layout = Some(layout);
        self.cols = layout.cols;
        self.page_items = (((list.height() - inset) / layout.item.y).floor() as usize).max(1) * layout.cols;
        layout
    }

    /// This frame's scrolling (see `ScrollView::update`), keeping the keyboard cursor in view
    /// after it moves. The bottom `inset` of `list` is under the action bar.
    fn update_scroll(&mut self, ui: &Ui, layout: &Layout, list: Rect, inset: f32) {
        let len = self.entries.len();
        let reveal = (std::mem::take(&mut self.reveal) && len > 0).then(|| {
            let top = (self.selected / layout.cols) as f32 * layout.item.y;
            top..top + layout.item.y + inset
        });
        if self.pan_blocked(ui.ctx()) {
            self.scroll.pan.ignore();
        }
        self.scroll.update(ui, list, layout.rows(len) as f32 * layout.item.y + inset, reveal);
    }

    /// Files dragged out of an explorer can drop onto a folder, onto the listing (this
    /// folder), or onto the path bar (the Up button or a breadcrumb); Ctrl copies instead of
    /// moving. Returns the folder that would receive a drop now, for highlighting.
    fn handle_drop(&mut self, f: &Frame, list: Rect, bar_drop: Option<PathBuf>) -> Option<PathBuf> {
        let (Some(drag), Some(p)) = (&f.drag, f.input.pos) else { return None };
        // The floating action bar isn't part of the list: files dragged inside nex and dropped
        // on it stay put. (Those from another app land in this folder: see `drop_external`.)
        let over_list = list.contains(p) && !bar_covers(self.bar_rect, p);
        // Files from another machine can't land here.
        if drag.origin != self.origin() {
            if f.input.released && over_list {
                let origin = drag.origin.clone();
                self.accepts_from(&origin);
            }
            return None;
        }
        let target = if bar_drop.is_some() {
            bar_drop
        } else if over_list {
            Some(self.folder_at(p, &drag.paths).unwrap_or_else(|| self.dir.clone()))
        } else {
            None
        }?;
        let op = if SHORTCUTS.copy_drag(&f.input.mods) { Op::Copy } else { Op::Move };
        // Moving files into the folder they're already in does nothing; don't advertise it.
        let useful = op == Op::Copy || drag.paths.iter().any(|path| path.parent() != Some(target.as_path()));
        if !useful {
            return None;
        }
        if f.input.released {
            let ctx = f.ui.ctx();
            if let Some(drag) = DragAndDrop::take_payload::<ExplorerDrag>(ctx) {
                self.start_op(ctx, op, drag.paths.clone(), target.clone());
                self.clear_selection();
            }
        }
        Some(target)
    }

    /// While typing to find a name: a small glass pill with the query in the listing's corner,
    /// above the `inset` the action bar takes.
    fn find_pill(&self, f: &Frame, list: Rect, inset: f32) {
        let Some(find) = &self.find else { return };
        let (painter, c, k) = (f.painter, f.c, f.s.scale);
        let font = FontId::proportional(f.s.font - 0.5);
        let col = if find.missed { ERROR } else { c.text_bright };
        let galley = painter.layout_no_wrap(find.query.clone(), font, col);
        let h = f.s.row.max(26.0 * k);
        let w = (galley.size().x + h + 14.0 * k).min(list.width() - 16.0);
        let r = Rect::from_min_size(Pos2::new(list.right() - w - 10.0, list.bottom() - inset - h - 10.0), Vec2::new(w, h));
        glass::floating(painter, r, h / 2.0, c);
        if find.missed {
            painter.rect_stroke(r, h / 2.0, Stroke::new(1.0_f32, ERROR.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        paint_glyph(painter, Pos2::new(r.left() + h * 0.55, r.center().y), h * 0.5, FIND_GLYPH, c.text_dim);
        let left = r.left() + h;
        painter.with_clip_rect(r.shrink(4.0)).galley(Pos2::new(left, r.center().y - galley.size().y / 2.0), galley, col);
    }

    /// The item under `pos`, unless the floating action bar covers it there.
    pub(super) fn item_under(&self, layout: &Layout, pos: Pos2) -> Option<usize> {
        if bar_covers(self.bar_rect, pos) {
            return None;
        }
        layout.item_at(pos, self.scroll.pos, self.entries.len())
    }
}
