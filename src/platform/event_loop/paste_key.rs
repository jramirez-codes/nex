//! The paste shortcut, noted before egui sees it.

/// The last paste key (Ctrl+V / Cmd+V, with or without Shift) seen by the window, for the
/// app to notice a paste that egui made no `Paste` event for (the clipboard held no text).
/// 0: none, 1: without Shift, 2: with Shift.
static PASTE_KEY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// A paste key went down (see `winit_app`).
pub fn paste_key_pressed(shift: bool) {
    PASTE_KEY.store(if shift { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
}

/// Whether a paste key went down since the last call, and if so whether Shift was held.
pub fn take_paste_key() -> Option<bool> {
    match PASTE_KEY.swap(0, std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        n => Some(n == 2),
    }
}
