//! The OS's blur behind the see-through window (`background-style = wallpaper`). X11 and GNOME have no blur API: there it reports no blur. KDE Wayland blurs through `org_kde_kwin_blur`.

/// Asks the OS to blur what is behind the window (`on`), or to stop. Called when the window
/// first draws and whenever `background-style` changes. Stub: does nothing yet.
pub fn set_backdrop(ctx: &egui::Context, frame: &eframe::Frame, on: bool) {
    let _ = (ctx, frame, on);
}

/// Whether the OS blurs what is behind the window right now. Read every frame, as it can
/// change while nex runs. Stub: never yet.
pub fn backdrop_blurred(ctx: &egui::Context) -> bool {
    let _ = ctx;
    false
}
