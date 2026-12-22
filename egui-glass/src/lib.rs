//! Apple-style "Liquid Glass" for egui: glass that bends, blurs and tints what is behind it,
//! with dispersion at its edge, a specular rim and a soft shadow. The optics are ported from
//! rust-glass (<https://github.com/MasterKPG/rust-glass>, MIT OR Apache-2.0).
//!
//! Call [`install`] once with the app's GL context, then [`paint`] glass behind your content,
//! or wrap a frame's content in [`show`]. Without a GL renderer (iOS's wgpu, tests, GLES 2,
//! [`set_enabled`] off) the same calls draw a flat [`fallback`].
//!
//! - `material.rs`: [`Material`], its presets and its shader uniforms.
//! - `geometry.rs`: pure geometry the renderer uses (regions, squircles, blur levels).
//! - `fallback.rs`: the flat look.
//! - `panel.rs`: the capture-free pane glass mesh.
//! - `restyle.rs`: glass callbacks kept reachable, so moving, fading or replaying a shape
//!   takes its glass along ([`restyle()`], [`glass_in`]).
//! - `backdrop/`: what was painted behind each glass, frame to frame, so an unchanged
//!   backdrop's blurred capture is kept (feature `glow`).
//! - `gl/`: the egui_glow renderer and its GLSL shaders (feature `glow`).

pub mod fallback;
pub mod geometry;
mod material;
mod panel;
mod restyle;

#[cfg(feature = "glow")]
mod backdrop;
#[cfg(feature = "glow")]
mod gl;

#[cfg(feature = "glow")]
use std::sync::{Arc, Mutex};

use egui::{Color32, Context, Frame, Id, InnerResponse, Painter, Rect, Shape, Ui};

pub use material::Material;
pub use restyle::{Glass, glass_in, restyle, testing};

/// How much work the renderer does per glass element. Chosen by [`install`]: `Mobile` on
/// OpenGL ES, `Desktop` on desktop OpenGL.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    /// Half-resolution capture, 3 blur levels, single-tap dispersion, and one capture shared
    /// by glass close together that is painted one right after another in the same layer
    /// (nothing between them, so the shared capture misses nothing).
    Mobile,
    /// Full-resolution capture and 5 blur levels.
    Desktop,
}

impl Quality {
    /// How many times the capture is halved into the blur chain (the chain has one more
    /// level: the capture itself).
    pub const fn blur_levels(self) -> u32 {
        match self {
            Quality::Mobile => 3,
            Quality::Desktop => 5,
        }
    }

    /// The capture's resolution against the framebuffer.
    pub const fn capture_scale(self) -> f32 {
        match self {
            Quality::Mobile => 0.5,
            Quality::Desktop => 1.0,
        }
    }
}

/// The renderer as kept in the context's data.
#[cfg(feature = "glow")]
#[derive(Clone)]
struct Installed(Arc<Mutex<gl::Renderer>>);

#[cfg(feature = "glow")]
fn renderer_id() -> Id {
    Id::new("egui_glass::renderer")
}

fn enabled_id() -> Id {
    Id::new("egui_glass::enabled")
}

/// The GL context [`install`] takes: eframe's `CreationContext::gl`. Without the `glow`
/// feature there is none to have, so it can only be `None`.
#[cfg(feature = "glow")]
pub type Gl = Arc<glow::Context>;
/// The GL context [`install`] takes; without the `glow` feature there is none.
#[cfg(not(feature = "glow"))]
pub type Gl = std::convert::Infallible;

/// Sets up the glass renderer for `gl` and keeps it in `ctx`'s data. This is cheap: it only
/// asks the driver for its versions, and the shaders compile when glass first paints, so a
/// window with glass turned off never builds them. With no GL context, or one too old for it
/// (GLES 2), it keeps nothing and glass draws the [`fallback`]; so does glass whose shaders
/// then fail to compile.
#[cfg(feature = "glow")]
pub fn install(ctx: &Context, gl: Option<Gl>) {
    let Some(gl) = gl else { return };
    let tracker = backdrop::Plugin::tracker(ctx);
    if let Some(renderer) = gl::Renderer::new(&gl, ctx.clone(), tracker) {
        ctx.data_mut(|d| d.insert_temp(renderer_id(), Installed(Arc::new(Mutex::new(renderer)))));
    }
}

/// Tells glass that what is behind it changed in a way egui's shapes don't show, such as the
/// window's clear color or a native texture's pixels: every glass captures its backdrop
/// afresh on its next paint. Glass keeps a blurred backdrop between frames only while the
/// shapes painted behind it stay the same.
pub fn invalidate(ctx: &Context) {
    #[cfg(feature = "glow")]
    if let Some(tracker) = ctx.with_plugin(|p: &mut backdrop::Plugin| p.tracker.clone()) {
        if let Ok(mut t) = tracker.lock() {
            t.invalidate();
        }
    }
    #[cfg(not(feature = "glow"))]
    let _ = ctx;
}

/// Counters of the installed renderer, for tests and measurements.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Whether the GL programs are built (they build on the first glass paint).
    pub built: bool,
    /// Backdrop captures: each copies the framebuffer and runs the blur chain.
    pub captures: u64,
    /// Glass drawn from a capture taken earlier, this frame or before, without capturing.
    pub reuses: u64,
}

/// The installed renderer's [`Stats`]; `None` without one.
#[doc(hidden)]
pub fn stats(ctx: &Context) -> Option<Stats> {
    #[cfg(feature = "glow")]
    {
        let installed: Installed = ctx.data(|d| d.get_temp(renderer_id()))?;
        installed.0.lock().ok().map(|r| r.stats())
    }
    #[cfg(not(feature = "glow"))]
    {
        let _ = ctx;
        None
    }
}

/// Without the `glow` feature there is no renderer to build: glass draws the [`fallback`].
#[cfg(not(feature = "glow"))]
pub fn install(_ctx: &Context, _gl: Option<Gl>) {}

/// Turns real glass on or off (on by default). Off, glass draws the [`fallback`].
pub fn set_enabled(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(enabled_id(), on));
}

/// Whether glass is turned on (see [`set_enabled`]); it draws only if [`is_active`] too.
pub fn is_enabled(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(enabled_id())).unwrap_or(true)
}

#[cfg(feature = "glow")]
fn renderer(ctx: &Context) -> Option<Installed> {
    if !is_enabled(ctx) {
        return None;
    }
    let installed: Installed = ctx.data(|d| d.get_temp(renderer_id()))?;
    let broken = installed.0.lock().map_or(true, |r| r.is_broken());
    (!broken).then_some(installed)
}

/// Whether real glass draws: a renderer is installed and working, and glass is enabled.
/// Otherwise [`paint`] and [`show`] draw the [`fallback`].
pub fn is_active(ctx: &Context) -> bool {
    #[cfg(feature = "glow")]
    {
        renderer(ctx).is_some()
    }
    #[cfg(not(feature = "glow"))]
    {
        let _ = ctx;
        false
    }
}

/// The quality the installed renderer runs at; `None` when glass isn't active.
pub fn quality(ctx: &Context) -> Option<Quality> {
    #[cfg(feature = "glow")]
    {
        renderer(ctx).and_then(|r| r.0.lock().ok().map(|r| r.quality()))
    }
    #[cfg(not(feature = "glow"))]
    {
        let _ = ctx;
        None
    }
}

/// Paints glass at `rect` with corners of `radius` points. Paint the content on it after.
pub fn paint(painter: &Painter, rect: Rect, radius: f32, mat: &Material) {
    let idx = painter.add(Shape::Noop);
    painter.set(idx, glass_shape(painter, rect, radius, mat, Some(Slot { layer: painter.layer_id(), idx: idx.0 })));
}

/// Paints pane glass at `rect` with corners of `radius` points, without sampling the
/// backdrop: what is behind shows through the tint as it is (the OS blurs the wallpaper
/// behind a see-through window). Cheap enough for large surfaces that repaint often, such as
/// terminal panes. It draws `mat`'s tint, body, glow, top highlight, two-tone rim, shadow
/// and corners, and ignores its refraction, blur, dispersion, saturation and magnification.
/// With glass turned off (see [`set_enabled`]) it draws the flat [`fallback::panel`]. Paint
/// the content on it after.
pub fn panel(painter: &Painter, rect: Rect, radius: f32, mat: &Material) {
    // `add` applies the painter's opacity to these shapes, unlike a paint callback's, so it
    // doesn't go into the material too.
    painter.add(panel_shape(painter.ctx(), rect, radius, mat));
}

/// The shape [`panel()`] adds, for painting later or elsewhere.
pub fn panel_shape(ctx: &Context, rect: Rect, radius: f32, mat: &Material) -> Shape {
    if !is_enabled(ctx) {
        return fallback::panel(rect, radius, mat);
    }
    panel::shape(rect, radius, mat, ctx.pixels_per_point())
}

/// The shape [`paint`] adds: the glass's paint callback, or the [`fallback`] shapes. Glass
/// added this way never shares its capture with other glass (see [`Quality::Mobile`]).
pub fn shape(painter: &Painter, rect: Rect, radius: f32, mat: &Material) -> Shape {
    glass_shape(painter, rect, radius, mat, None)
}

/// Where in its layer a glass shape goes: glass right after other glass in the same layer
/// (nothing painted between them) can share that glass's capture on [`Quality::Mobile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) layer: egui::LayerId,
    pub(crate) idx: usize,
}

fn glass_shape(painter: &Painter, rect: Rect, radius: f32, mat: &Material, slot: Option<Slot>) -> Shape {
    #[cfg(not(feature = "glow"))]
    let _ = slot;
    #[cfg(feature = "glow")]
    if let Some(installed) = renderer(painter.ctx()) {
        // A callback is drawn as it is, so the painter's fade goes into the material.
        let mut mat = *mat;
        mat.opacity *= painter.opacity();
        if mat.opacity <= 0.0 {
            return Shape::Noop;
        }
        let pass = painter.ctx().cumulative_pass_nr();
        let Ok(planned) = installed.0.lock().map(|mut r| r.plan(pass, rect, &mat, slot)) else {
            return fallback::shapes(rect, radius, &mat);
        };
        let call = restyle::Call { rect, draw: geometry::draw_rect(rect, &mat), radius, mat, planned: Some((pass, planned)), serial: 0 };
        return restyle::callback(call, Some(installed.0));
    }
    #[cfg(not(feature = "glow"))]
    let _ = painter;
    fallback::shapes(rect, radius, mat)
}

/// Shows `add` in `frame` on glass of `mat`, its corners the frame's. The frame's fill and
/// shadow give way to the glass; its stroke and margins stay. Without real glass (see
/// [`is_active`]) the frame shows as it is.
pub fn show<R>(ui: &mut Ui, frame: Frame, mat: &Material, add: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    if !is_active(ui.ctx()) {
        return frame.show(ui, add);
    }
    let behind = ui.painter().add(Shape::Noop);
    let inner = frame.fill(Color32::TRANSPARENT).shadow(egui::Shadow::NONE).show(ui, add);
    let slot = Slot { layer: ui.painter().layer_id(), idx: behind.0 };
    let glass = glass_shape(ui.painter(), inner.response.rect, frame.corner_radius.average(), mat, Some(slot));
    ui.painter().set(behind, glass);
    inner
}

#[cfg(test)]
mod tests {
    use egui::{pos2, vec2};

    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(10.0, 10.0), vec2(200.0, 100.0))
    }

    #[test]
    fn panel_is_flat_with_glass_off() {
        let ctx = Context::default();
        set_enabled(&ctx, false);
        assert_eq!(panel_shape(&ctx, rect(), 12.0, &Material::PANEL), fallback::panel(rect(), 12.0, &Material::PANEL));
    }

    #[test]
    fn panel_takes_the_painters_opacity_once() {
        let ctx = Context::default();
        let mut shapes = Vec::new();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            let mut painter = ctx.layer_painter(egui::LayerId::background());
            painter.set_opacity(0.5);
            panel(&painter, rect(), 12.0, &Material::PANEL);
        });
        shapes.extend(output.shapes.into_iter().map(|s| s.shape));
        let mut want = panel_shape(&ctx, rect(), 12.0, &Material::PANEL);
        egui::epaint::shape_transform::adjust_colors(&mut want, |c| *c = c.gamma_multiply(0.5));
        assert_eq!(shapes, [want]);
    }
}
