//! The floating edit menu over a terminal selection on a touch screen (`ui::edit_menu` draws
//! it): it opens when a finger lifts after selecting, offers Copy, Paste, Select All, Open and
//! Search as they apply, follows the selection while it scrolls, hides while a finger is down
//! and goes away on a tap elsewhere, typing, Back (Escape) or when the selection is cleared.
//! Mice never see it.

use egui::Rect;

use crate::app::App;
use crate::pane::PaneId;
use crate::ui::edit_menu::MenuItem;

/// The edit menu over pane `pane`'s selection.
pub(in crate::app) struct EditMenu {
    pub(in crate::app) pane: PaneId,
    /// What it offers, worked out when it opened (reading the clipboard isn't free).
    pub(in crate::app) items: Vec<MenuItem>,
    /// Where it takes taps this frame; `None` while hidden or fading out.
    pub(in crate::app) rect: Option<Rect>,
    /// Going away: fading out, taking no taps.
    pub(in crate::app) closing: bool,
}

/// What Open opens: a web address, or a path in the pane's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum OpenTarget {
    Url(String),
    Path(String),
}

/// What a selection could open, by its text alone: an `http`/`https` URL, or something that
/// reads as a path. `None` for anything else (several lines, spaces, a plain word).
pub(in crate::app) fn open_target(text: &str) -> Option<OpenTarget> {
    let _ = text;
    None
}

/// The menu's buttons, in order, at most `MAX_ITEMS`: Copy when something is selected, Paste
/// when the clipboard has text, Select All, Open when `open` (the selection is a URL or an
/// existing path), Search for a one-line selection.
pub(in crate::app) fn menu_items(selected: Option<&str>, clipboard_has_text: bool, open: bool) -> Vec<MenuItem> {
    let _ = (selected, clipboard_has_text, open);
    Vec::new()
}

impl App {
    /// A finger lifted after selecting in terminal `id`: show the menu over the selection.
    pub(in crate::app) fn open_edit_menu(&mut self, id: PaneId) {
        let _ = id;
    }

    /// Each frame: draw the menu (hidden while a finger is down), follow the selection, run
    /// what was tapped, and drop it once it has faded out.
    pub(in crate::app) fn show_edit_menu(&mut self, ctx: &egui::Context) {
        let _ = ctx;
    }

    /// Fade the menu out; with `clear_selection`, clear the selection it was over too.
    pub(in crate::app) fn close_edit_menu(&mut self, clear_selection: bool) {
        let _ = clear_selection;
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
