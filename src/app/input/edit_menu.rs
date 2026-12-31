//! The floating edit menu over a terminal's or a note's selection (`ui::overlays::edit_menu` draws it): it opens when
//! a finger lifts after selecting, or (smaller) when a mouse drag or double or triple click
//! ends, or on a right click over the selection; it offers Copy, Paste, Select All, Open and
//! Search as they apply, follows the selection while it scrolls, hides while a finger is down
//! and goes away on a tap elsewhere, typing, Back (Escape) or when the selection is cleared.
//! A key typed while it shows closes it and goes on to the shell. Over a note it offers Cut,
//! Copy, Paste, Select Line and Select All instead, as they apply (`note_menu_items`).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use egui::Rect;

use crate::app::App;
use crate::app::workspace::panes::Pane;
use crate::pane::{Axis, PaneId};
use crate::remote::machine::{Location, Machine};
use crate::terminal::search::Search;
use crate::ui::overlays::edit_menu::{MAX_ITEMS, MenuItem, MenuOutcome, MenuSpec, MenuStyle, edit_menu_styled};
use crate::uri::{OpenTarget, is_web_url, open_target};

/// The edit menu over pane `pane`'s selection.
pub(in crate::app) struct EditMenu {
    pub(in crate::app) pane: PaneId,
    /// What it offers, worked out when it opened (reading the clipboard isn't free).
    pub(in crate::app) items: Vec<MenuItem>,
    /// Where it takes taps this frame; `None` while hidden or fading out.
    pub(in crate::app) rect: Option<Rect>,
    /// Going away: fading out, taking no taps.
    pub(in crate::app) closing: bool,
    /// A finger's menu, or a mouse's.
    style: MenuStyle,
    /// What Open opens, when the selection is a URL or an existing path.
    open: Option<OpenTarget>,
    /// Where the selection was last seen, so a fading menu stays put.
    target: Option<Rect>,
    /// Not drawn yet: the click that opened it is no tap elsewhere.
    pub(in crate::app) fresh: bool,
}

/// What kind of pane a menu is over: what its selection and its buttons act on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Terminal,
    Note,
}

/// A note menu's buttons, in order: Cut and Copy when something is selected, Paste when the
/// clipboard has text, Read (the Reading aid) and Select Line when something is selected, then
/// Select All. Not capped at `MAX_ITEMS`: the menu fits them by dropping its labels.
pub(in crate::app) fn note_menu_items(selected: bool, clipboard_has_text: bool) -> Vec<MenuItem> {
    let mut items = Vec::with_capacity(6);
    if selected {
        items.extend([MenuItem::Cut, MenuItem::Copy]);
    }
    if clipboard_has_text {
        items.push(MenuItem::Paste);
    }
    if selected {
        items.extend([MenuItem::Read, MenuItem::SelectLine]);
    }
    items.push(MenuItem::SelectAll);
    items
}

/// The menu's buttons, in order, at most `MAX_ITEMS`: Copy when something is selected, Paste
/// when the clipboard has text, Select All, Open when `open` (the selection is a URL or an
/// existing path), Search for a one-line selection.
pub(in crate::app) fn menu_items(selected: Option<&str>, clipboard_has_text: bool, open: bool) -> Vec<MenuItem> {
    let mut items = Vec::with_capacity(MAX_ITEMS + 1);
    if selected.is_some() {
        items.push(MenuItem::Copy);
    }
    if clipboard_has_text {
        items.push(MenuItem::Paste);
    }
    items.push(MenuItem::SelectAll);
    if open && selected.is_some() {
        items.push(MenuItem::Open);
    }
    if selected.is_some_and(|s| !s.contains('\n') && s.chars().count() <= 200) {
        items.push(MenuItem::Search);
    }
    if items.len() > MAX_ITEMS {
        items.retain(|i| *i != MenuItem::SelectAll);
    }
    items.truncate(MAX_ITEMS);
    items
}

/// `path` against `base`: `~/…` against the home folder, an absolute path as is.
fn resolve_local(path: &str, base: &Path) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        return crate::platform::home_dir().unwrap_or_else(|| PathBuf::from("/")).join(rest);
    }
    base.join(path)
}

impl App {
    /// What Open would open for `text` selected in pane `id`: a URL, or a path that exists
    /// (in a local pane) or that is plausibly there (in a remote one, which can't be asked
    /// from here; the Files pane shows if it is missing).
    fn openable(&mut self, id: PaneId, text: &str) -> Option<OpenTarget> {
        // A long press selects a word, which stops at `:`: the link under the selection's
        // start is the whole address.
        if let Some(url) = self.link_under_selection(id) {
            return Some(OpenTarget::Url(url));
        }
        match open_target(text)? {
            url @ OpenTarget::Url(_) => Some(url),
            OpenTarget::Path(path) => {
                if let Some(cwd) = self.pane_cwd(id) {
                    resolve_local(&path, &cwd).exists().then_some(OpenTarget::Path(path))
                } else if matches!(self.pane_location_or_home(id).machine, Machine::Remote(_)) && (path.contains('/') || path.starts_with('~')) {
                    Some(OpenTarget::Path(path))
                } else {
                    None
                }
            }
        }
    }

    /// The `http(s)` link the one-line selection in pane `id` starts in, if any.
    fn link_under_selection(&mut self, id: PaneId) -> Option<String> {
        let t = self.panes.terminal(id)?;
        let term = t.term.lock();
        let range = term.selection.as_ref()?.to_range(&term)?;
        if range.start.line != range.end.line {
            return None;
        }
        let uri = self.input.links.link_at(&term, range.start)?.uri;
        is_web_url(&uri).then_some(uri)
    }

    /// What kind of pane `id` a menu would be over, if it can have one.
    fn target_of(&self, id: PaneId) -> Option<Target> {
        if self.panes.is_terminal(id) { Some(Target::Terminal) } else { self.panes.note(id).map(|_| Target::Note) }
    }

    /// Where pane `id`'s body is on screen, for keeping its menu inside.
    fn menu_bounds(&self, id: PaneId, target: Target) -> Option<Rect> {
        let rects = if target == Target::Note { &self.frame.card_rects } else { &self.frame.term_rects };
        let rect = rects.iter().find(|(p, _)| *p == id)?.1;
        let view = self.frame.term_views.iter().find(|(p, _)| *p == id && target == Target::Terminal);
        Some(view.map_or(rect, |(_, v)| rect.intersect(*v)))
    }

    /// Whether pane `id` has a selection.
    fn has_menu_selection(&self, id: PaneId, target: Target) -> bool {
        match target {
            Target::Terminal => self.panes.terminal(id).is_some_and(|t| t.term.lock().selection.is_some()),
            // A long press on empty space has no selection but still a place to point at.
            Target::Note => self.panes.note(id).is_some_and(|n| n.selection_rect().is_some()),
        }
    }

    /// The buttons for pane `id`'s selection now, and what Open would open.
    fn menu_for(&mut self, id: PaneId, style: MenuStyle) -> (Vec<MenuItem>, Option<OpenTarget>) {
        if self.target_of(id) == Some(Target::Note) {
            let selected = self.panes.note(id).is_some_and(|n| n.has_selection());
            // As for a terminal: desktops can't be asked what the clipboard holds.
            let paste = style == MenuStyle::Mouse || crate::platform::clipboard_text().is_some();
            let mut items = note_menu_items(selected, paste);
            // A note isn't edited while its search field is open.
            if self.panes.note(id).is_some_and(|n| n.finding()) {
                items.retain(|i| *i != MenuItem::Cut);
            }
            return (items, None);
        }
        let selected = self.panes.terminal(id).and_then(|t| t.selection_text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let open = selected.as_deref().and_then(|s| self.openable(id, s));
        // Desktops can't be asked what the clipboard holds (egui owns it): a mouse menu always offers Paste.
        let paste = style == MenuStyle::Mouse || crate::platform::clipboard_text().is_some() || crate::platform::clipboard_has_image();
        let items = menu_items(selected.as_deref(), paste, open.is_some());
        (items, open)
    }

    /// Where pane `id`'s selection is on screen: one row, its cells; several, the pane's full
    /// width. `None` when there is none, or it is wholly scrolled out of view.
    fn selection_rect(&self, id: PaneId) -> Option<Rect> {
        if self.target_of(id) == Some(Target::Note) {
            return self.panes.note(id)?.selection_rect();
        }
        let rect = self.frame.term_rects.iter().find(|(p, _)| *p == id)?.1;
        let m = self.pane_metrics(id);
        let t = self.panes.terminal(id)?;
        let term = t.term.lock();
        let range = term.selection.as_ref()?.to_range(&term)?;
        let offset = term.grid().display_offset() as i32;
        let lines = term.screen_lines() as i32;
        let (first, last) = (range.start.line.0 + offset, range.end.line.0 + offset);
        if last < 0 || first >= lines {
            return None;
        }
        let (top, bottom) = (first.max(0), last.min(lines - 1));
        let (left, right) = if first == last {
            (rect.left() + range.start.column.0 as f32 * m.width, rect.left() + (range.end.column.0 + 1) as f32 * m.width)
        } else {
            (rect.left(), rect.right())
        };
        Some(Rect::from_min_max(egui::pos2(left, rect.top() + top as f32 * m.height), egui::pos2(right, rect.top() + (bottom + 1) as f32 * m.height)))
    }

    /// A finger lifted after selecting in terminal `id`: show the menu over the selection.
    pub(in crate::app) fn open_edit_menu(&mut self, id: PaneId, style: MenuStyle) {
        if !self.cfg.selection_menu {
            return;
        }
        let (items, open) = self.menu_for(id, style);
        self.input.edit_menu =
            (!items.is_empty()).then_some(EditMenu { pane: id, items, rect: None, closing: false, style, open, target: None, fresh: true });
    }

    /// Each frame: draw the menu (hidden while a finger is down), follow the selection, run
    /// what was tapped, and drop it once it has faded out.
    pub(in crate::app) fn show_edit_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.input.edit_menu.as_ref() else { return };
        let pane = menu.pane;
        let Some(target) = self.target_of(pane) else {
            self.input.edit_menu = None;
            return;
        };
        let Some(pane_rect) = self.menu_bounds(pane, target) else {
            self.input.edit_menu = None;
            return;
        };
        let selected = self.has_menu_selection(pane, target);
        let now = self.selection_rect(pane);
        // A terminal's finger is tracked by its press; a note's by the pane it went down on.
        let finger = self.input.mouse.finger_down() || (self.input.mouse.note_finger == Some(pane) && ctx.input(|i| i.any_touches()));
        let avoid = self.chrome.keyboard_button.rect;
        let Some(menu) = self.input.edit_menu.as_mut() else { return };
        if !selected || now.is_none() {
            menu.closing = true;
        }
        menu.target = now.or(menu.target);
        // A note's click that opened this menu can reach it, faded in from the one before.
        let opened_now = std::mem::take(&mut menu.fresh) && target == Target::Note;
        let Some(target) = menu.target else {
            self.input.edit_menu = None;
            return;
        };
        let bounds = pane_rect.intersect(ctx.content_rect());
        let visible = !menu.closing && !finger;
        let items = menu.items.clone();
        let style = menu.style;
        let spec = MenuSpec { target, bounds, avoid, items: &items, visible, style };
        let shown = edit_menu_styled(ctx, egui::Id::new(("edit-menu", pane)), &spec);
        let Some(menu) = self.input.edit_menu.as_mut() else { return };
        menu.rect = shown.rect;
        match shown.outcome {
            MenuOutcome::Open => {}
            MenuOutcome::Tapped(item) => self.run_edit_item(ctx, pane, item),
            MenuOutcome::Dismissed if opened_now => {}
            MenuOutcome::Dismissed => self.close_edit_menu(true),
        }
        if let Some(menu) = self.input.edit_menu.as_ref()
            && menu.closing
            && shown.alpha <= 0.0
        {
            self.input.edit_menu = None;
        }
    }

    /// What tapping `item` does in pane `pane`.
    fn run_edit_item(&mut self, ctx: &egui::Context, pane: PaneId, item: MenuItem) {
        if self.target_of(pane) == Some(Target::Note) {
            return self.run_note_item(ctx, pane, item);
        }
        match item {
            MenuItem::Copy => {
                if let Some(text) = self.panes.terminal(pane).and_then(|t| t.selection_text()).filter(|s| !s.is_empty()) {
                    self.clipboard_toast(ctx, "Copied", &text);
                    ctx.copy_text(text);
                }
                self.close_edit_menu(true);
            }
            MenuItem::Paste => {
                let desktop = self.input.edit_menu.as_ref().is_some_and(|m| m.style == MenuStyle::Mouse);
                self.close_edit_menu(true);
                if desktop {
                    // egui owns the clipboard here: the Paste event comes next frame.
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                } else {
                    self.paste_clipboard(ctx, pane);
                }
            }
            MenuItem::SelectAll => {
                if let Some(t) = self.panes.terminal(pane) {
                    let mut term = t.term.lock();
                    let mut sel = Selection::new(SelectionType::Simple, Point::new(term.topmost_line(), Column(0)), Side::Left);
                    sel.update(Point::new(term.bottommost_line(), term.last_column()), Side::Right);
                    term.selection = Some(sel);
                }
                let style = self.input.edit_menu.as_ref().map_or(MenuStyle::Touch, |m| m.style);
                let (items, open) = self.menu_for(pane, style);
                if let Some(menu) = self.input.edit_menu.as_mut() {
                    menu.items = items;
                    menu.open = open;
                }
            }
            MenuItem::Open => {
                match self.input.edit_menu.as_ref().and_then(|m| m.open.clone()) {
                    Some(OpenTarget::Url(url)) => (self.input.open_link)(OsStr::new(&url)),
                    Some(OpenTarget::Path(path)) => self.open_path_pane(ctx, pane, &path),
                    None => {}
                }
                self.close_edit_menu(true);
            }
            // The editor's items: a terminal's menu never offers them.
            MenuItem::Cut | MenuItem::SelectLine | MenuItem::Read => self.close_edit_menu(false),
            MenuItem::Search => {
                if let Some(text) = self.panes.terminal(pane).and_then(|t| t.selection_text()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
                {
                    let mut search = Search::new(pane);
                    search.query = text;
                    self.input.search = Some(search);
                }
                self.close_edit_menu(true);
            }
        }
    }

    /// What tapping `item` does in note pane `pane`.
    fn run_note_item(&mut self, ctx: &egui::Context, pane: PaneId, item: MenuItem) {
        match item {
            MenuItem::Cut => {
                if let Some(text) = self.panes.note_mut(pane).and_then(|n| n.cut()).filter(|s| !s.is_empty()) {
                    self.clipboard_toast(ctx, "Cut", &text);
                    ctx.copy_text(text);
                }
                self.close_edit_menu(false);
            }
            MenuItem::Copy => {
                if let Some(text) = self.panes.note(pane).and_then(|n| n.copy()).filter(|s| !s.is_empty()) {
                    self.clipboard_toast(ctx, "Copied", &text);
                    ctx.copy_text(text);
                }
                self.close_edit_menu(true);
            }
            MenuItem::Paste => {
                let desktop = self.input.edit_menu.as_ref().is_some_and(|m| m.style == MenuStyle::Mouse);
                self.close_edit_menu(false);
                if desktop {
                    // egui owns the clipboard here: the Paste event comes next frame, to the focused pane.
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                } else if let Some(text) = crate::platform::clipboard_text() {
                    if let Some(n) = self.panes.note_mut(pane) {
                        n.paste(&text);
                    }
                    self.clipboard_toast(ctx, "Pasted", &text);
                } else {
                    self.toast(ctx, "Nothing to paste");
                }
            }
            MenuItem::SelectLine | MenuItem::SelectAll => {
                if let Some(n) = self.panes.note_mut(pane) {
                    if item == MenuItem::SelectLine {
                        n.select_line();
                    } else {
                        n.select_all();
                    }
                }
                let style = self.input.edit_menu.as_ref().map_or(MenuStyle::Touch, |m| m.style);
                let (items, _) = self.menu_for(pane, style);
                if let Some(menu) = self.input.edit_menu.as_mut() {
                    menu.items = items;
                }
            }
            MenuItem::Read => {
                // The selection stays, so the text is laid out as it is while it's read.
                self.close_edit_menu(false);
                if !self.panes.note_mut(pane).is_some_and(|n| n.start_reading()) {
                    self.toast(ctx, "Nothing to read here");
                }
                ctx.request_repaint();
            }
            MenuItem::Open | MenuItem::Search => self.close_edit_menu(false),
        }
    }

    /// Open a Files pane beside `pane`, at `path` (its folder, if it is a file), resolved
    /// against the folder `pane` is in.
    fn open_path_pane(&mut self, ctx: &egui::Context, pane: PaneId, path: &str) {
        let at = self.pane_location_or_home(pane);
        let dir = match &at.machine {
            Machine::Local => {
                let full = resolve_local(path, &at.dir);
                if full.is_dir() { full } else { full.parent().map_or(at.dir.clone(), Path::to_path_buf) }
            }
            // The remote side's `~` stays as it is, as in `pane_location`.
            Machine::Remote(_) => {
                let full = if path.starts_with('/') || path.starts_with('~') { PathBuf::from(path) } else { at.dir.join(path) };
                if path.ends_with('/') { full } else { full.parent().map_or(at.dir.clone(), Path::to_path_buf) }
            }
        };
        let b = self.explorer_at(ctx, Location { machine: at.machine, dir });
        let new = self.add_pane(Pane::Explorer(b), None);
        self.attach_split(ctx, pane, Axis::Horizontal, new);
    }

    /// Fade the menu out; with `clear_selection`, clear the selection it was over too.
    pub(in crate::app) fn close_edit_menu(&mut self, clear_selection: bool) {
        let Some(menu) = self.input.edit_menu.as_mut() else { return };
        menu.closing = true;
        let pane = menu.pane;
        if !clear_selection {
            return;
        }
        if let Some(t) = self.panes.terminal(pane) {
            t.term.lock().selection = None;
        } else if let Some(n) = self.panes.note_mut(pane) {
            n.clear_selection();
        }
    }

    /// Where the menu takes taps, while it shows.
    pub(in crate::app) fn edit_menu_rect(&self) -> Option<Rect> {
        self.input.edit_menu.as_ref().and_then(|m| m.rect)
    }

    /// The menu's buttons while it shows (not while closing).
    pub(in crate::app) fn edit_menu_items(&self) -> Option<&[MenuItem]> {
        self.input.edit_menu.as_ref().filter(|m| !m.closing).map(|m| m.items.as_slice())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items() {
        use MenuItem::*;
        assert_eq!(menu_items(None, false, false), [SelectAll]);
        assert_eq!(menu_items(Some("x"), true, true), [Copy, Paste, Open, Search]);
        assert_eq!(menu_items(Some("x"), false, false), [Copy, SelectAll, Search]);
        assert_eq!(menu_items(Some("a\nb"), false, false), [Copy, SelectAll]);
        assert_eq!(menu_items(Some(&"x".repeat(201)), false, false), [Copy, SelectAll]);
        assert_eq!(menu_items(None, true, true), [Paste, SelectAll]);
        for selected in [None, Some("x"), Some("a\nb")] {
            for clip in [false, true] {
                for open in [false, true] {
                    assert!(menu_items(selected, clip, open).len() <= MAX_ITEMS);
                }
            }
        }
    }
}
