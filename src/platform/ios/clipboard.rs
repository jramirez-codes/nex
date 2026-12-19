//! The system clipboard, through `UIPasteboard`. egui has no clipboard of its own on iOS,
//! only one inside the app, so nex reads and writes this one itself: text fields paste from
//! it, and whatever nex copies is mirrored to it. An image on it (a screenshot, a photo
//! copied from Photos or Safari) is read as the bytes the copying app put there, PNG, JPEG,
//! HEIC…, never re-encoded unless the app only left a `UIImage`.

use std::time::SystemTime;

use objc2::rc::Retained;
use objc2_foundation::{NSData, NSString};
use objc2_ui_kit::UIPasteboard;

use crate::platform::{MAX_IMAGE_BYTES, PastedImage, image_file_name};

/// Image types read as they are, best first, with their MIME types.
const IMAGE_TYPES: &[(&str, &str)] = &[
    ("public.png", "image/png"),
    ("public.jpeg", "image/jpeg"),
    ("public.heic", "image/heic"),
    ("org.webmproject.webp", "image/webp"),
    ("com.compuserve.gif", "image/gif"),
    ("public.tiff", "image/tiff"),
];

/// The text on the system clipboard, if it holds any. (iOS shows its "pasted from" banner.)
pub fn clipboard_text() -> Option<String> {
    // SAFETY: reading the general pasteboard's string is safe from any thread.
    let text = unsafe { UIPasteboard::generalPasteboard().string() }?.to_string();
    (!text.is_empty()).then_some(text)
}

/// Whether the clipboard holds an image. Cheap, and asks iOS nothing the user is shown.
pub fn clipboard_has_image() -> bool {
    // SAFETY: `hasImages` only looks at the pasteboard's types; safe from any thread.
    unsafe { UIPasteboard::generalPasteboard().hasImages() }
}

/// Whether the clipboard holds text.
pub(super) fn clipboard_has_text() -> bool {
    // SAFETY: as `hasImages`.
    unsafe { UIPasteboard::generalPasteboard().hasStrings() }
}

/// The image on the clipboard, read in full: `Ok(None)` when it holds none, `Err` when it
/// couldn't be read or is over [`MAX_IMAGE_BYTES`]. Blocks while it reads (iOS may ask the
/// user to allow the paste first): call it on a worker thread, never in a frame.
pub fn clipboard_image() -> Result<Option<PastedImage>, String> {
    let board = UIPasteboard::generalPasteboard();
    if !clipboard_has_image() {
        return Ok(None);
    }
    let found = IMAGE_TYPES.iter().find_map(|(uti, mime)| {
        let data: Option<Retained<NSData>> = board.dataForPasteboardType(&NSString::from_str(uti));
        data.map(|d| (d, Some(*mime)))
    });
    let (data, mime) = match found {
        Some(found) => found,
        // Only a UIImage (some apps copy one): as PNG.
        // SAFETY: `image` is the first image on the pasteboard, or nil.
        None => match unsafe { board.image() }.and_then(|image| image.png_representation()) {
            Some(png) => (png, Some("image/png")),
            None => return Err("couldn't read the image".into()),
        },
    };
    if data.len() > MAX_IMAGE_BYTES {
        return Err(format!("it's over {} MB", MAX_IMAGE_BYTES / (1024 * 1024)));
    }
    let bytes = data.to_vec();
    let name = image_file_name(None, mime, &bytes[..bytes.len().min(16)], SystemTime::now());
    Ok(Some(PastedImage { bytes, name }))
}

/// Mirror what nex copied this frame (egui's copy commands) to the system clipboard.
pub fn mirror_copies(ctx: &egui::Context) {
    let copied: Option<String> =
        ctx.output(|o| o.commands.iter().rev().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }));
    if let Some(text) = copied {
        // SAFETY: setting the general pasteboard's string is safe from any thread.
        unsafe { UIPasteboard::generalPasteboard().setString(Some(&NSString::from_str(&text))) };
    }
}
