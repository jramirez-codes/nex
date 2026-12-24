//! The shared UI kit: colors, animation, painting primitives, icons, toasts, notices and small widgets.
//! Everything here is stateless (or owns its own tiny state, like `Glide`) and is reused by
//! the window chrome, the panes and the file explorer.
//!
//! Start with `theme` (the colors) and `surfaces` (the glass and cards drawn with them), then:
//!
//! - `motion`: easing, tweens, scrolling and flings.
//! - `overlays`: dialogs, menus, notices and toasts.
//! - `icons`: every icon, app tile and file-type glyph.
//! - `mascot`: the collie on the Files tab.
//! - `widgets`: icon buttons, the scrollbar, `PaneFrame` and the `Segmented` control.
//! - `nav`: the keys that move around a list.
//! - `search_bar`: the floating search field of a terminal and a note.
//!
//! A pane that draws its own content wants `motion::scroll`, `nav`, `overlays::sheet` and `widgets`.

pub mod icons;
pub mod mascot;
pub mod motion;
pub mod nav;
pub mod overlays;
pub mod search_bar;
pub mod surfaces;
pub mod theme;
pub mod widgets;
