//! The nex collie that marks the Files tab.
//!
//! - `dog`: paints it. Start here.
//! - `keyframes`: how each part of it moves during its wake-up intro.
//! - `geometry`: the affine maps and polygon work the painting needs.

pub mod dog;
mod geometry;
mod keyframes;

/// Equal, but for rounding.
#[cfg(test)]
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}
