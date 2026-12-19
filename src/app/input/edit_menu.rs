//! The floating edit menu over a terminal selection (`ui::edit_menu` draws it): it opens when
//! a finger lifts after selecting, or (smaller) when a mouse drag or double or triple click
//! ends, or on a right click over the selection; it offers Copy, Paste, Select All, Open and
//! Search as they apply, follows the selection while it scrolls, hides while a finger is down
//! and goes away on a tap elsewhere, typing, Back (Escape) or when the selection is cleared.
//! A key typed while it shows closes it and goes on to the shell.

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
use crate::ui::edit_menu::{MAX_ITEMS, MenuItem, MenuOutcome, MenuStyle, edit_menu_styled};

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
}

/// What Open opens: a web address, or a path in the pane's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum OpenTarget {
    Url(String),
    Path(String),
}

/// What a selection could open, by its text alone: an `http`/`https` URL, or something that
/// reads as a path. `None` for anything else (several lines, spaces, a plain word, and any
/// other `scheme://`, such as `ftp://`).
pub(in crate::app) fn open_target(text: &str) -> Option<OpenTarget> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 1024 || text.chars().any(char::is_whitespace) {
        return None;
    }
    for scheme in ["http://", "https://"] {
        if text.get(..scheme.len()).is_some_and(|p| p.eq_ignore_ascii_case(scheme)) {
            let url = text.trim_end_matches(['.', ',', ';', ':', ')', ']', '\'', '"']);
            return (url.len() > scheme.len()).then(|| OpenTarget::Url(url.to_string()));
        }
    }
    if text.contains("://") {
        return None;
    }
    // A `:line` or `:line:column` suffix (compiler output) isn't part of the path.
    let mut path = text.trim_end_matches(':');
    while let Some((head, tail)) = path.rsplit_once(':')
        && !tail.is_empty()
        && tail.bytes().all(|b| b.is_ascii_digit())
    {
        path = head.trim_end_matches(':');
    }
    let rooted = path.starts_with('/') || path.starts_with("~/") || path.starts_with("./") || path.starts_with("../");
    let named = path.contains('/') || path.trim_matches('.').contains('.');
    ((rooted || named) && !path.trim_matches(['/', '.', '~']).is_empty()).then(|| OpenTarget::Path(path.to_string()))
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
        let lower = uri.to_ascii_lowercase();
        (lower.starts_with("http://") || lower.starts_with("https://")).then_some(uri)
    }

    /// The buttons for pane `id`'s selection now, and what Open would open.
    fn menu_for(&mut self, id: PaneId, style: MenuStyle) -> (Vec<MenuItem>, Option<OpenTarget>) {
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
        self.input.edit_menu = (!items.is_empty()).then_some(EditMenu { pane: id, items, rect: None, closing: false, style, open, target: None });
    }

    /// Each frame: draw the menu (hidden while a finger is down), follow the selection, run
    /// what was tapped, and drop it once it has faded out.
    pub(in crate::app) fn show_edit_menu(&mut self, ctx: &egui::Context) {
        let Some(menu) = self.input.edit_menu.as_ref() else { return };
        let pane = menu.pane;
        let Some(pane_rect) = self.frame.term_rects.iter().find(|(p, _)| *p == pane).map(|(_, r)| *r) else {
            self.input.edit_menu = None;
            return;
        };
        let Some(t) = self.panes.terminal(pane) else {
            self.input.edit_menu = None;
            return;
        };
        let selected = t.term.lock().selection.is_some();
        let now = self.selection_rect(pane);
        let finger = self.input.mouse.finger_down();
        let avoid = self.chrome.keyboard_button.rect;
        let Some(menu) = self.input.edit_menu.as_mut() else { return };
        if !selected || now.is_none() {
            menu.closing = true;
        }
        menu.target = now.or(menu.target);
        let Some(target) = menu.target else {
            self.input.edit_menu = None;
            return;
        };
        let bounds = pane_rect.intersect(ctx.content_rect());
        let visible = !menu.closing && !finger;
        let items = menu.items.clone();
        let style = menu.style;
        let shown = edit_menu_styled(ctx, egui::Id::new(("edit-menu", pane)), target, bounds, avoid, &items, visible, style);
        let Some(menu) = self.input.edit_menu.as_mut() else { return };
        menu.rect = shown.rect;
        match shown.outcome {
            MenuOutcome::Open => {}
            MenuOutcome::Tapped(item) => self.run_edit_item(ctx, pane, item),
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
        if clear_selection && let Some(t) = self.panes.terminal(pane) {
            t.term.lock().selection = None;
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

    fn path(s: &str) -> Option<OpenTarget> {
        Some(OpenTarget::Path(s.to_string()))
    }

    fn url(s: &str) -> Option<OpenTarget> {
        Some(OpenTarget::Url(s.to_string()))
    }

    #[test]
    fn urls() {
        assert_eq!(open_target("https://example.com/a?b=1"), url("https://example.com/a?b=1"));
        assert_eq!(open_target("http://example.com)."), url("http://example.com"));
        assert_eq!(open_target("HTTPS://EXAMPLE.COM"), url("HTTPS://EXAMPLE.COM"));
        assert_eq!(open_target("https://"), None);
        assert_eq!(open_target("ftp://example.com"), None);
    }

    #[test]
    fn paths() {
        assert_eq!(open_target("src/main.rs:42:"), path("src/main.rs"));
        assert_eq!(open_target("src/main.rs:42:7"), path("src/main.rs"));
        assert_eq!(open_target("/etc/hosts"), path("/etc/hosts"));
        assert_eq!(open_target("~/notes.txt"), path("~/notes.txt"));
        assert_eq!(open_target("./run.sh"), path("./run.sh"));
        assert_eq!(open_target("Cargo.toml"), path("Cargo.toml"));
    }

    #[test]
    fn not_openable() {
        for text in ["hello", "two words", "a\nb", "", "   "] {
            assert_eq!(open_target(text), None, "{text:?}");
        }
        assert_eq!(open_target(&"a/".repeat(600)), None);
    }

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
