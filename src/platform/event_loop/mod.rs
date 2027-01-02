//! eframe on nex's own winit event loop.
//!
//! - `winit_app`: `WinitApp`, which runs the window. Start here.
//! - `paste_key`: the paste shortcut `winit_app` saw, for the app to ask about.
//! - `suspended`: the app being suspended, for the app to ask about.
//! - `gl`: eframe's GL context, for Liquid Glass.

pub mod gl;
pub mod paste_key;
pub mod suspended;
pub mod winit_app;
