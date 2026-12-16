//! An image pasted on a phone (from the clipboard, or committed by the on-screen keyboard),
//! kept as the app it came from gave it, and the name it gets on the host. Shared by every OS
//! so the naming is tested on desktops; only Android makes one today.

use std::time::SystemTime;

/// The most bytes of an image nex reads to paste: more is refused rather than held in memory.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

/// An image to paste into a terminal pane: its bytes as the source app gave them (PNG, JPEG,
/// WebP…, never re-encoded) and the file name it gets on the host ([`image_file_name`]).
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub struct PastedImage {
    pub bytes: Vec<u8>,
    pub name: String,
}

impl std::fmt::Debug for PastedImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PastedImage({:?}, {} bytes)", self.name, self.bytes.len())
    }
}

/// The file name for a pasted image: the source's `display_name` when it has a usable one
/// (only its last path part, made safe for a file name, with the image's extension added if
/// it has none), else `paste-<local time>.<ext>`. The extension comes from `mime`, else from
/// the bytes' signature (`head`, the first bytes of the image).
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn image_file_name(display_name: Option<&str>, mime: Option<&str>, head: &[u8], now: SystemTime) -> String {
    // Placeholder until the naming lands (part 1).
    let _ = (display_name, mime, head, now);
    "paste.png".to_string()
}
