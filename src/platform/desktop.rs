//! Stubs shared by the desktop backends (Linux, macOS, Windows): no on-screen keyboard,
//! haptics, microphone permission prompt or system bars, a physical keyboard and a full-size
//! screen, and egui does the clipboard's text itself.

pub use super::downloads::downloads_dir;

/// Panes run shells on this machine.
pub const LOCAL_SHELLS: bool = true;

/// A desktop screen: settings default to their full forms.
pub const SMALL_SCREEN: bool = false;

/// A physical keyboard.
pub const SOFT_KEYBOARD: bool = false;

/// No system Back key: a keyboard's Browser Back key does nothing.
pub const SYSTEM_BACK: bool = false;

/// Desktop windows have no system bars or on-screen keyboard drawn over them.
pub fn content_rect_px() -> Option<[f32; 4]> {
    None
}

/// Only the phones have an on-screen keyboard that types outside of key events.
pub fn typed_text() -> Vec<super::Typed> {
    Vec::new()
}

/// Desktops have no haptics to play.
pub fn haptic(_kind: super::Haptic) {}

pub fn sync_soft_keyboard(_ctx: &egui::Context) {}

/// Desktops aren't handed `nex://` links yet.
pub fn opened_links(_ctx: &egui::Context) -> Vec<String> {
    Vec::new()
}

/// Whether the on-screen keyboard is up, as far as the system has said.
pub fn soft_keyboard_visible() -> Option<bool> {
    None
}

/// Desktops ask for the microphone themselves when it's opened, or don't ask at all.
pub fn mic_allowed() -> bool {
    true
}

pub fn ask_mic() {}

/// Opening the mic is all it takes here.
pub fn prepare_mic() -> Result<(), super::MicRefused> {
    Ok(())
}

/// Only Android reads images off the clipboard this way (desktops read them with
/// [`ClipboardFiles`](super::ClipboardFiles)).
pub fn clipboard_has_image() -> bool {
    false
}

/// See [`clipboard_has_image`].
pub fn clipboard_image() -> Result<Option<super::PastedImage>, String> {
    Ok(None)
}

/// egui reads and writes the system clipboard itself here (Ctrl+V reaches text fields), so
/// nex never needs to.
pub fn clipboard_text() -> Option<String> {
    None
}

/// egui already puts what nex copies on the system clipboard.
pub fn mirror_copies(_ctx: &egui::Context) {}
