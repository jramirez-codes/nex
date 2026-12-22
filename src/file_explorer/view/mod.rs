//! Drawing an explorer pane. `path_bar.rs` draws the top bar (Back / Forward / Up,
//! breadcrumbs or the location field, the view controls); this file the listing with its
//! scrolling, drops, type-to-find pill and context menu; `action_bar.rs` the bottom bar with
//! job progress and the delete confirmation; `properties.rs` the Properties dialog; and
//! `items.rs` the rows, tiles and drag ghost.

mod action_bar;
pub(super) mod items;
mod path_bar;
pub(super) mod properties;

use std::path::PathBuf;

use egui::{Align2, Color32, DragAndDrop, FontId, Id, Painter, PointerButton, Pos2, Rect, Response, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::pane::PaneId;
use crate::platform::SHORTCUTS;
use crate::ui::icons::file_icons::paint_glyph;
use crate::ui::theme::{ERROR, Theme};
use crate::ui::widgets::scrollbar_held;

use crate::config::View;
use crate::file_explorer::FileExplorer;
use crate::file_explorer::fs::transfer::{Clip, Op, clipboard};
use crate::file_explorer::input::{Command, ExplorerDrag, PointerInput};
use crate::file_explorer::view::items::{ItemState, Layout, Sizes, name_rect, paint_row, paint_tile, sizes};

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
        let list_bottom = self.action_bar_area(&mut f, rect, clip.as_deref());
        let list = Rect::from_min_max(Pos2::new(rect.left(), bar.bottom() + 4.0), Pos2::new(rect.right(), list_bottom));
        if list.is_positive() {
            self.listing(&mut f, list, bar_drop, clip.as_deref());
        }
        let commands = std::mem::take(&mut f.commands);
        self.apply(&ctx, commands);
        self.delete_dialog(&ctx, pane, c);
        self.properties_dialog(&ctx, pane, c);
    }

    /// The listing: pointer gestures, scrolling, drops, items and the right-click menu.
    fn listing(&mut self, f: &mut Frame, list: Rect, bar_drop: Option<PathBuf>, clip: Option<&Clip>) {
        let layout = self.update_layout(&f.s, list);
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
            let item = f.input.pos.and_then(|p| layout.item_at(p, self.scroll.pos, self.entries.len()));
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
        self.update_scroll(f.ui, &layout, list);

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
        let content_h = layout.rows(self.entries.len()) as f32 * layout.item.y;
        self.scroll.scrollbar(f.ui, f.painter, list, scrollbar_id(f.pane), content_h);
        self.find_pill(f, list);
        self.context_menu(&resp, clip.is_some(), &mut f.commands);
    }

    /// Lay items out for `list`, remembering the layout for hit tests and keyboard paging.
    fn update_layout(&mut self, s: &Sizes, list: Rect) -> Layout {
        let layout = match self.view {
            View::List => Layout { list, cols: 1, item: Vec2::new(list.width(), s.row) },
            View::Grid => {
                let cols = ((list.width() / s.tile.x).floor() as usize).max(1);
                Layout { list, cols, item: Vec2::new(list.width() / cols as f32, s.tile.y) }
            }
        };
        self.layout = Some(layout);
        self.cols = layout.cols;
        self.page_items = ((list.height() / layout.item.y).floor() as usize).max(1) * layout.cols;
        layout
    }

    /// This frame's scrolling (see `ScrollView::update`), keeping the keyboard cursor in view
    /// after it moves.
    fn update_scroll(&mut self, ui: &Ui, layout: &Layout, list: Rect) {
        let len = self.entries.len();
        let reveal = (std::mem::take(&mut self.reveal) && len > 0).then(|| {
            let top = (self.selected / layout.cols) as f32 * layout.item.y;
            top..top + layout.item.y
        });
        if self.pan_blocked(ui.ctx()) {
            self.scroll.pan.ignore();
        }
        self.scroll.update(ui, list, layout.rows(len) as f32 * layout.item.y, reveal);
    }

    /// Files dragged out of an explorer can drop onto a folder, onto the listing (this
    /// folder), or onto the path bar (the Up button or a breadcrumb); Ctrl copies instead of
    /// moving. Returns the folder that would receive a drop now, for highlighting.
    fn handle_drop(&mut self, f: &Frame, list: Rect, bar_drop: Option<PathBuf>) -> Option<PathBuf> {
        let (Some(drag), Some(p)) = (&f.drag, f.input.pos) else { return None };
        // Files from another machine can't land here.
        if drag.origin != self.origin() {
            if f.input.released && list.contains(p) {
                let origin = drag.origin.clone();
                self.accepts_from(&origin);
            }
            return None;
        }
        let target = if bar_drop.is_some() {
            bar_drop
        } else if list.contains(p) {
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

    /// The visible rows (or tiles), the rename field, and an error or "Empty folder" message.
    fn paint_items(&mut self, f: &Frame, layout: &Layout, list: Rect, drop_target: Option<&PathBuf>, clip: Option<&Clip>) {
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
        let hover = f
            .input
            .pos
            .filter(|_| !self.touch && f.drag.is_none() && f.ui.rect_contains_pointer(list))
            .and_then(|p| layout.item_at(p, self.scroll.pos, len));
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

    /// While typing to find a name: a small pill with the query in the listing's corner.
    fn find_pill(&self, f: &Frame, list: Rect) {
        let Some(find) = &self.find else { return };
        let (painter, c, k) = (f.painter, f.c, f.s.scale);
        let font = FontId::proportional(f.s.font - 0.5);
        let col = if find.missed { ERROR } else { c.text_bright };
        let galley = painter.layout_no_wrap(find.query.clone(), font, col);
        let h = f.s.row.max(26.0 * k);
        let w = (galley.size().x + h + 14.0 * k).min(list.width() - 16.0);
        let r = Rect::from_min_size(Pos2::new(list.right() - w - 10.0, list.bottom() - h - 10.0), Vec2::new(w, h));
        painter.rect_filled(r.translate(Vec2::new(0.0, 2.0)), h / 2.0, Color32::from_black_alpha(60));
        painter.rect_filled(r, h / 2.0, c.card.gamma_multiply(2.0).to_opaque());
        painter.rect_stroke(
            r,
            h / 2.0,
            Stroke::new(1.0_f32, if find.missed { ERROR.gamma_multiply(0.6) } else { f.c.accent.gamma_multiply(0.7) }),
            StrokeKind::Inside,
        );
        paint_glyph(painter, Pos2::new(r.left() + h * 0.55, r.center().y), h * 0.5, FIND_GLYPH, c.text_dim);
        let left = r.left() + h;
        painter.with_clip_rect(r.shrink(4.0)).galley(Pos2::new(left, r.center().y - galley.size().y / 2.0), galley, col);
    }

    /// The right-click menu: what can be done with the clicked items, or (on empty space)
    /// in this folder.
    fn context_menu(&mut self, resp: &Response, has_clip: bool, commands: &mut Vec<Command>) {
        let on_item = self.menu_on_item || !self.marked.is_empty();
        let targets = if on_item { self.targets() } else { Vec::new() };
        let index = |p: &PathBuf| self.entries.iter().position(|e| &e.path == p);
        let single = match targets.as_slice() {
            [one] => index(one).map(|i| (i, self.entries[i].is_dir, one.clone())),
            _ => None,
        };
        let folder = single.as_ref().filter(|(_, dir, _)| *dir).map(|(i, _, _)| *i);
        let download = single.as_ref().map(|(i, _, _)| *i).filter(|&i| self.can_download(i));
        self.poll_open_with();
        let file_apps = single
            .as_ref()
            .filter(|(_, dir, _)| !dir)
            .and_then(|(_, _, path)| self.open_with.as_ref().filter(|o| &o.path == path))
            .map(|o| o.apps.clone());
        let (view, hidden, n) = (self.view, self.show_hidden, targets.len());
        let mut picked = None;
        resp.context_menu(|ui| {
            ui.set_min_width(200.0);
            let item = |ui: &mut Ui, label: RichText, cmd: Command, picked: &mut Option<Command>| {
                if ui.button(label).clicked() {
                    *picked = Some(cmd);
                    ui.close();
                }
            };
            if n > 0 {
                if let Some((i, _, _)) = single {
                    item(ui, "Open".into(), Command::Open(i), &mut picked);
                }
                if let Some(apps) = &file_apps {
                    ui.menu_button("Open With", |ui| {
                        ui.set_min_width(180.0);
                        match apps.as_ref() {
                            None => {
                                ui.weak("Looking for apps…");
                            }
                            Some(list) if list.is_empty() => {
                                ui.weak("No apps found");
                            }
                            Some(list) => {
                                for (k, app) in list.iter().enumerate() {
                                    let label = if app.default {
                                        RichText::new(format!("{}  (default)", app.name)).strong()
                                    } else {
                                        app.name.as_str().into()
                                    };
                                    item(ui, label, Command::OpenWith(k), &mut picked);
                                }
                            }
                        }
                    });
                }
                if folder.is_some() {
                    item(ui, "Open Terminal Here".into(), Command::OpenTerminal(folder), &mut picked);
                }
                if let Some(i) = download {
                    item(ui, "Download".into(), Command::Download(i), &mut picked);
                }
                ui.separator();
                item(ui, "Copy".into(), Command::Copy, &mut picked);
                item(ui, "Cut".into(), Command::Cut, &mut picked);
                if let (true, Some(f)) = (has_clip, folder) {
                    item(ui, "Paste into folder".into(), Command::PasteInto(f), &mut picked);
                }
                ui.separator();
                if single.is_some() {
                    item(ui, "Rename…".into(), Command::Rename, &mut picked);
                }
                item(ui, (if n > 1 { "Copy paths" } else { "Copy path" }).into(), Command::CopyPath, &mut picked);
                if single.is_some() {
                    item(ui, "Properties…".into(), Command::Properties(false), &mut picked);
                }
                ui.separator();
                item(ui, RichText::new("Delete…").color(ERROR), Command::Delete, &mut picked);
                return;
            }
            if has_clip {
                item(ui, "Paste here".into(), Command::Paste, &mut picked);
                ui.separator();
            }
            item(ui, "Create Folder…".into(), Command::NewFolder, &mut picked);
            item(ui, "Create Empty File…".into(), Command::NewFile, &mut picked);
            item(ui, "Open Terminal Here".into(), Command::OpenTerminal(None), &mut picked);
            ui.separator();
            item(ui, "Select…".into(), Command::SelectMode, &mut picked);
            item(ui, "Select all".into(), Command::SelectAll, &mut picked);
            ui.separator();
            item(ui, (if view == View::List { "Grid view" } else { "List view" }).into(), Command::ToggleView, &mut picked);
            item(ui, (if hidden { "Hide hidden files" } else { "Show hidden files" }).into(), Command::ToggleHidden, &mut picked);
            ui.separator();
            item(ui, "Folder Properties…".into(), Command::Properties(true), &mut picked);
        });
        commands.extend(picked);
    }
}
