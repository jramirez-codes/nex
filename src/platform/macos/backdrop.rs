//! The OS's blur behind the see-through window (`background-style = wallpaper`). macOS blurs
//! through the window server (CGS blur radius). It reports blur once that call has succeeded.

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::runtime::AnyObject;
use objc2_app_kit::NSView;
use objc2_foundation::NSInteger;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// winit's radius for its own `set_blur`.
const BLUR_RADIUS: i64 = 80;

static BLURRED: AtomicBool = AtomicBool::new(false);

// Private, but Terminal.app uses them, and winit's `Window::set_blur` calls them the same way.
// eframe doesn't expose its winit window, so nex can't call that.
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSMainConnectionID() -> *mut AnyObject;
    fn CGSSetWindowBackgroundBlurRadius(connection_id: *mut AnyObject, window_id: NSInteger, radius: i64) -> i32;
}

/// Asks the window server to blur what is behind the window (`on`), or to stop. Called when
/// the window first draws and whenever `background-style` changes.
pub fn set_backdrop(_ctx: &egui::Context, frame: &eframe::Frame, on: bool) {
    let set = window_number(frame).is_some_and(|number| set_radius(number, if on { BLUR_RADIUS } else { 0 }));
    BLURRED.store(on && set, Ordering::Relaxed);
}

/// Whether the window server blurs what is behind the window: the last call asked for it and
/// succeeded.
pub fn backdrop_blurred(_ctx: &egui::Context) -> bool {
    BLURRED.load(Ordering::Relaxed)
}

/// The window server's number for the window, once it has one.
fn window_number(frame: &eframe::Frame) -> Option<NSInteger> {
    let handle = frame.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    // SAFETY: winit's handle points at the window's live content view, and eframe calls
    // `update` on the main thread.
    let view: &NSView = unsafe { appkit.ns_view.cast().as_ref() };
    let number = view.window()?.windowNumber();
    (number > 0).then_some(number)
}

fn set_radius(window: NSInteger, radius: i64) -> bool {
    // SAFETY: the signatures are winit's; both take plain values, and the connection is this
    // process's own.
    let error = unsafe { CGSSetWindowBackgroundBlurRadius(CGSMainConnectionID(), window, radius) };
    if error != 0 {
        eprintln!("nex: can't set the window's background blur: CGError {error}");
    }
    error == 0
}
