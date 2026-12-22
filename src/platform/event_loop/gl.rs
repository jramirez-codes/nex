//! The GL context eframe draws with.

/// eframe's GL context, for Liquid Glass (`egui_glass::install`); none on iOS, where eframe
/// draws with wgpu.
#[cfg(not(target_os = "ios"))]
pub fn gl_context(cc: &eframe::CreationContext<'_>) -> Option<egui_glass::Gl> {
    cc.gl.clone()
}

#[cfg(target_os = "ios")]
pub fn gl_context(_cc: &eframe::CreationContext<'_>) -> Option<egui_glass::Gl> {
    None
}
