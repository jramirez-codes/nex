//! Fonts, and text typed on a phone's keyboard.
//!
//! - `fontdb`: font lookup by scanning font folders (macOS, Windows, Android). Start here.
//! - `autospace`: the space typed after a glided (swiped) word (Android).
//! - `text_edit`: a text field's change as Backspaces and typing (iOS).

#[cfg(any(target_os = "android", test))]
pub mod autospace;
#[cfg(not(target_os = "linux"))]
pub mod fontdb;
#[cfg(any(target_os = "ios", test))]
pub mod text_edit;
