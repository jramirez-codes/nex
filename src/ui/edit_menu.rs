//! The floating edit menu over selected terminal text on a touch screen, as iOS's edit menu
//! draws it: a Liquid Glass capsule (flat where glass can't draw) of icon-and-label buttons,
//! 44pt tall, separated by hairlines, centred above the selection (below it when there's no
//! room above), kept inside the pane and clear of the keyboard button. It glides to where the
//! selection goes and fades in and out. The app decides what it offers and does what was
//! tapped (`app/input/edit_menu.rs`).

use egui::{Id, Rect, Vec2};

/// The buttons' height: a touch target.
pub const HEIGHT: f32 = 44.0;
/// The most buttons the menu shows.
pub const MAX_ITEMS: usize = 4;
/// How long the menu takes to fade in or out (seconds).
pub const FADE: f64 = 0.2;
/// The gap between the menu and the selection, and the least room kept to `bounds`' edges.
pub const GAP: f32 = 8.0;

/// One of the menu's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MenuItem {
    Copy,
    Paste,
    SelectAll,
    Open,
    Search,
}

impl MenuItem {
    /// The button's label.
    pub fn label(self) -> &'static str {
        match self {
            MenuItem::Copy => "Copy",
            MenuItem::Paste => "Paste",
            MenuItem::SelectAll => "Select All",
            MenuItem::Open => "Open",
            MenuItem::Search => "Search",
        }
    }
}

/// What became of the menu this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuOutcome {
    /// Showing (or hidden, or fading), nothing tapped.
    Open,
    /// This button was tapped.
    Tapped(MenuItem),
    /// A tap landed somewhere else while it showed.
    Dismissed,
}

/// The menu's frame: what happened, where it takes taps, and how far it has faded in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuShown {
    pub outcome: MenuOutcome,
    /// Where it is while it shows and takes taps; `None` while hidden or fading out.
    pub rect: Option<Rect>,
    /// 0 (gone) to 1 (fully shown). Once it is 0 with `visible` false, the caller can stop
    /// showing it.
    pub alpha: f32,
}

/// Where a menu of `size` goes for a selection shown at `target`: centred on it sideways,
/// `GAP` above it, or `GAP` below when there's no room above, inside `bounds` (`GAP` from its
/// edges), and moved off `avoid` (the keyboard button).
pub fn place(size: Vec2, target: Rect, bounds: Rect, avoid: Option<Rect>) -> Rect {
    let _ = (target, avoid);
    Rect::from_min_size(bounds.min, size)
}

/// Show the menu `id` with `items` for the selection at `target`, kept inside `bounds` and
/// off `avoid`. While `visible` is false it fades out (or stays hidden) where it last was and
/// takes no taps. Draws on the foreground layer, over everything.
pub fn edit_menu(ctx: &egui::Context, id: Id, target: Rect, bounds: Rect, avoid: Option<Rect>, items: &[MenuItem], visible: bool) -> MenuShown {
    let _ = (ctx, id, target, bounds, avoid, items, visible);
    MenuShown { outcome: MenuOutcome::Open, rect: None, alpha: 0.0 }
}
