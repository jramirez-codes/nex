//! What the chrome is made of: glass, cards, fades and ink.
//!
//! - `glass`: the glass materials by name (pill, pane, notice, sheet). Start here for a new surface.
//! - `paint`: cards, tracks, captions and faded text.
//! - `backdrop`: whether the wallpaper shows behind the window this frame.
//! - `ink`: a fill that spreads like ink.
//! - `raster`: shapes rendered to an image, for the OS to show outside the window.
//! - `screen`: the whole screen, a phone's system bars included.

pub mod backdrop;
pub mod glass;
pub mod ink;
pub mod paint;
pub mod raster;
pub mod screen;
