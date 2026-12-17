//! An image pasted on a phone (from the clipboard, or committed by the on-screen keyboard),
//! kept as the app it came from gave it, and the name it gets on the host. Shared by every OS
//! so the naming is tested on desktops; only the phones (Android, iOS) make one. Also
//! [`save_image`]: image bytes saved to a temp file on this machine, for a desktop paste or
//! drop to upload.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The most bytes of an image nex reads to paste: more is refused rather than held in memory.
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

/// An image to paste into a terminal pane: its bytes as the source app gave them (PNG, JPEG,
/// WebP…, never re-encoded) and the file name it gets on the host ([`image_file_name`]).
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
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
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub fn image_file_name(display_name: Option<&str>, mime: Option<&str>, head: &[u8], now: SystemTime) -> String {
    let ext = image_ext(mime, head);
    if let Some(name) = display_name.and_then(clean_name) {
        let has_ext = Path::new(&name).extension().is_some_and(|e| !e.is_empty());
        return if has_ext { name } else { format!("{name}.{ext}") };
    }
    let stamp = match crate::platform::format_local_time(now) {
        Some(t) => t.replace(' ', "-").replace(':', ""),
        None => now.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs().to_string(),
    };
    format!("paste-{stamp}.{ext}")
}

/// Save image bytes to a fresh temp folder as `<prefix>-<local time>.<ext>`
/// ("pasted-2026-11-17-1405.png"), for a paste or a drop that carried an image but no file.
pub fn save_image(bytes: &[u8], prefix: &str, ext: &str) -> std::io::Result<PathBuf> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let dir = std::env::temp_dir().join(format!("nex-paste-{}-{}", std::process::id(), stamp.as_nanos()));
    std::fs::create_dir_all(&dir)?;
    let name = match crate::platform::format_local_time(std::time::SystemTime::now()) {
        Some(t) => format!("{prefix}-{}.{ext}", t.replace(' ', "-").replace(':', "")),
        None => format!("{prefix}-{}.{ext}", stamp.as_secs()),
    };
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

/// The longest name taken from the source, in bytes.
const MAX_NAME_BYTES: usize = 120;

/// The extension for an image of type `mime`, else going by its first bytes, else `img`.
fn image_ext(mime: Option<&str>, head: &[u8]) -> &'static str {
    let mime = mime.map(|m| m.split(';').next().unwrap_or_default().trim().to_ascii_lowercase());
    match mime.as_deref() {
        Some("image/png") => "png",
        Some("image/jpeg" | "image/jpg") => "jpg",
        Some("image/webp") => "webp",
        Some("image/gif") => "gif",
        Some("image/heic") => "heic",
        Some("image/heif") => "heif",
        Some("image/avif") => "avif",
        Some("image/bmp") => "bmp",
        _ if head.starts_with(b"\x89PNG\r\n\x1a\n") => "png",
        _ if head.starts_with(b"\xff\xd8\xff") => "jpg",
        _ if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") => "webp",
        _ if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") => "gif",
        _ => "img",
    }
}

/// The last path part of `name`, without control characters, surrounding spaces or leading
/// dots, and at most [`MAX_NAME_BYTES`] long (keeping its extension). `None` if nothing is left.
fn clean_name(name: &str) -> Option<String> {
    let last = name.rsplit(['/', '\\']).next()?;
    let kept: String = last.chars().filter(|c| !c.is_control()).collect();
    let name = kept.trim().trim_start_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return None;
    }
    if name.len() <= MAX_NAME_BYTES {
        return Some(name.to_string());
    }
    // Cut before the extension; one too long to keep is cut like the rest of the name.
    if let Some(dot) = name.rfind('.') {
        let (stem, ext) = name.split_at(dot);
        let stem = cut(stem, MAX_NAME_BYTES.saturating_sub(ext.len()));
        if !stem.is_empty() {
            return Some(format!("{stem}{ext}"));
        }
    }
    Some(cut(name, MAX_NAME_BYTES).to_string())
}

/// The start of `s`: as many whole characters as fit in `max` bytes.
fn cut(s: &str, max: usize) -> &str {
    let end = (0..=max.min(s.len())).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n....";
    const JPEG: &[u8] = b"\xff\xd8\xff\xe0....";

    fn name(display_name: Option<&str>, mime: Option<&str>, head: &[u8]) -> String {
        image_file_name(display_name, mime, head, SystemTime::now())
    }

    #[test]
    fn names_from_the_source() {
        let from = |n| name(Some(n), Some("image/png"), PNG);
        assert_eq!(from("Screenshot_20261216.png"), "Screenshot_20261216.png");
        assert_eq!(from("IMG 1.JPG"), "IMG 1.JPG");
        assert_eq!(name(Some("photo"), Some("image/webp"), b""), "photo.webp");
        assert_eq!(from("../../etc/passwd"), "passwd.png");
        assert_eq!(from("a/b\\c.png"), "c.png");
        assert_eq!(from(".hidden.png"), "hidden.png");
        assert_eq!(from("bad\u{0}\nname.png"), "badname.png");
    }

    #[test]
    fn falls_back_to_paste_and_time() {
        for n in [None, Some(""), Some("   "), Some(".."), Some("/")] {
            let got = name(n, Some("image/png"), PNG);
            assert!(got.starts_with("paste-") && got.ends_with(".png"), "{got}");
            assert!(!got.contains([' ', ':', '/']), "{got}");
        }
    }

    #[test]
    fn extension_from_mime_then_signature() {
        assert_eq!(image_ext(Some("image/jpeg; charset=x"), b""), "jpg");
        assert_eq!(image_ext(Some("IMAGE/PNG"), b""), "png");
        assert_eq!(image_ext(None, PNG), "png");
        assert_eq!(image_ext(None, JPEG), "jpg");
        assert_eq!(image_ext(None, b"RIFF\x10\0\0\0WEBPVP8 "), "webp");
        assert_eq!(image_ext(None, b"GIF87a.."), "gif");
        assert_eq!(image_ext(None, b"GIF89a.."), "gif");
        assert_eq!(image_ext(None, b"what"), "img");
        assert_eq!(image_ext(Some("application/octet-stream"), JPEG), "jpg");
    }

    #[test]
    fn long_names_keep_their_extension() {
        for (stem, ext) in [("a".repeat(300), ".png"), ("é".repeat(200), ".jpg")] {
            let got = name(Some(&format!("{stem}{ext}")), None, b"");
            assert!(got.len() <= MAX_NAME_BYTES && got.ends_with(ext), "{got}");
        }
    }
}
