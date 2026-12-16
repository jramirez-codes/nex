//! The OS's blur behind the see-through window (`background-style = wallpaper`). Windows 11
//! (22H2 and later) blurs through DWM's Acrylic backdrop. Older Windows refuses the backdrop,
//! and nex reports no blur there.
//!
//! winit already made the window see-through with `DwmEnableBlurBehindWindow` over an empty
//! region. That only makes DWM honor the window's alpha and blurs nothing, so it stays as it
//! is: Acrylic draws beneath those clear pixels once the frame covers the client area.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{BOOL, HWND, S_OK};
use windows_sys::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWINDOWATTRIBUTE,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::UI::Controls::MARGINS;

static BLURRED: AtomicBool = AtomicBool::new(false);

/// Asks DWM to draw Acrylic behind the window (`on`), or to stop. Called when the window
/// first draws and whenever `background-style` changes.
pub fn set_backdrop(_ctx: &egui::Context, frame: &eframe::Frame, on: bool) {
    let Some(hwnd) = hwnd(frame) else {
        BLURRED.store(false, Ordering::Relaxed);
        return;
    };
    if on {
        // Acrylic is tinted by the window's theme, and nex is dark.
        let dark: BOOL = 1;
        set_attribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark);
    }
    let margins = margins(on);
    // SAFETY: `hwnd` is the live window, and `margins` outlives the call.
    unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) };
    let set = set_attribute::<DWM_SYSTEMBACKDROP_TYPE>(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop_type(on));
    BLURRED.store(on && set, Ordering::Relaxed);
}

/// Whether DWM draws Acrylic behind the window: the last call asked for it and succeeded.
pub fn backdrop_blurred(_ctx: &egui::Context) -> bool {
    BLURRED.load(Ordering::Relaxed)
}

fn hwnd(frame: &eframe::Frame) -> Option<HWND> {
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(window) => Some(window.hwnd.get()),
        _ => None,
    }
}

/// -1 on every side stretches the frame over the whole window; 0 puts it back.
fn margins(on: bool) -> MARGINS {
    let side = if on { -1 } else { 0 };
    MARGINS { cxLeftWidth: side, cxRightWidth: side, cyTopHeight: side, cyBottomHeight: side }
}

/// "Transient window" is DWM's name for Acrylic.
fn backdrop_type(on: bool) -> DWM_SYSTEMBACKDROP_TYPE {
    if on { DWMSBT_TRANSIENTWINDOW } else { DWMSBT_NONE }
}

/// Failing is expected on older Windows, which lacks these attributes, so it isn't logged.
fn set_attribute<T>(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> bool {
    // SAFETY: `hwnd` is the live window, and DWM reads `size_of::<T>()` bytes from `value`.
    let result = unsafe { DwmSetWindowAttribute(hwnd, attribute as u32, (value as *const T).cast::<c_void>(), size_of::<T>() as u32) };
    result == S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acrylic_covers_the_whole_window_only_when_on() {
        assert_eq!(backdrop_type(true), DWMSBT_TRANSIENTWINDOW);
        assert_eq!(backdrop_type(false), DWMSBT_NONE);
        assert_eq!(margins(true).cxLeftWidth, -1);
        assert_eq!(margins(false).cyBottomHeight, 0);
    }
}
