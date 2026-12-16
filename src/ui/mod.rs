//! The shared UI kit: colors, animation, painting primitives, icons, toasts, notices and small widgets.
//! Everything here is stateless (or owns its own tiny state, like `Glide`) and is reused by
//! the window chrome, the panes and the file explorer.

pub mod alert;
pub mod backdrop;
pub mod dog;
pub mod file_icons;
pub mod glide;
pub mod hold;
pub mod icons;
pub mod ink;
pub mod notice;
pub mod paint;
pub mod process;
pub mod raster;
pub mod theme;
pub mod tile;
pub mod toast;
pub mod touch_pan;
pub mod widgets;
