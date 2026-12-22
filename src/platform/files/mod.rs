//! Folders and files nex uses on every OS.
//!
//! - `downloads`: the Downloads folder on desktops (XDG user dirs on Linux). Start here.
//! - `pasted_image`: an image pasted on a phone, and saving image bytes to upload.
//! - `bundled`: the `nex-host` builds compiled into the phone apps.

pub mod bundled;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod downloads;
pub mod pasted_image;
