//! The shared UI kit: colors, animation, painting primitives, icons, toasts, notices and small widgets.
//! Everything here is stateless (or owns its own tiny state, like `Glide`) and is reused by
//! the window chrome, the panes and the file explorer.
//!
//! For panes that draw their own content: `scroll` (a scrolled view: wheel, finger and fling,
//! scrollbar), `nav` (the keys that move around a list), `sheet` (dialogs on glass) and, in
//! `widgets`, `PaneFrame` and the `Segmented` control. `Fling` is the momentum after a swipe.
//! `glass` names the glass materials (pills, panes, notices, sheets), so every surface of one
//! kind is the same glass.

pub mod alert;
pub mod backdrop;
pub mod callout;
pub mod dog;
pub mod dropdown;
pub mod edit_menu;
pub mod file_icons;
pub mod fling;
pub mod glass;
pub mod glide;
pub mod hold;
pub mod icons;
pub mod ink;
pub mod nav;
pub mod notice;
pub mod paint;
pub mod process;
pub mod raster;
pub mod scroll;
pub mod sheet;
pub mod theme;
pub mod tile;
pub mod toast;
pub mod touch_pan;
pub mod widgets;

pub use fling::Fling;
