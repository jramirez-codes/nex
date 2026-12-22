//! How things move: easing and tweens, and turning fingers and wheels into scrolling.
//!
//! - `glide`: easing curves, `Lerp`, `Tween` and `Glide`. Start here: everything animated uses it.
//! - `scroll`: `ScrollView`, a scrolled view with its wheel, finger, fling and scrollbar.
//! - `touch_pan`: `TouchPan`, a finger dragging a view.
//! - `fling`: `Fling`, the momentum after a swipe.
//! - `hold`: whether a finger is being held still.

pub mod fling;
pub mod glide;
pub mod hold;
pub mod scroll;
pub mod touch_pan;
