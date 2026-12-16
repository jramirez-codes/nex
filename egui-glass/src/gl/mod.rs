//! The GL renderer (egui_glow): per glass callback it captures the region behind the glass,
//! blurs it into a chain of half-size levels and draws the glass over it.
//!
//! STUB: holds the interface the rest of the crate calls; nothing is drawn yet.
#![allow(dead_code)] // STUB: goes once the renderer uses its shaders.

use std::sync::Arc;

use egui::{PaintCallbackInfo, Rect};
use egui_glow::ShaderVersion;

use crate::Quality;
use crate::material::Material;

/// The shaders, without their `#version` line (see [`version_line`]).
pub(crate) const QUAD_VERT: &str = include_str!("shaders/quad.vert");
pub(crate) const BLUR_FRAG: &str = include_str!("shaders/blur.frag");
pub(crate) const GLASS_FRAG: &str = include_str!("shaders/glass.frag");

/// The `#version` line the shaders get for `version`; `None` where glass can't draw
/// (GLES 2, GL 2.1).
pub(crate) fn version_line(version: ShaderVersion) -> Option<&'static str> {
    match version {
        ShaderVersion::Es300 => Some("#version 300 es\n"),
        ShaderVersion::Gl140 => Some("#version 330 core\n"),
        ShaderVersion::Es100 | ShaderVersion::Gl120 => None,
    }
}

pub(crate) struct Renderer {
    gl: Arc<glow::Context>,
    quality: Quality,
    broken: bool,
}

impl Renderer {
    /// A renderer for `gl`, its programs compiled; `None` where glass can't draw (see
    /// [`version_line`]) or a shader fails to compile (logged once).
    pub(crate) fn new(gl: &Arc<glow::Context>) -> Option<Self> {
        let version = ShaderVersion::get(gl);
        version_line(version)?;
        let quality = if matches!(version, ShaderVersion::Es300) { Quality::Mobile } else { Quality::Desktop };
        Some(Self { gl: gl.clone(), quality, broken: false })
    }

    pub(crate) fn quality(&self) -> Quality {
        self.quality
    }

    /// True once building its GL objects has failed (logged once): callers draw the fallback.
    pub(crate) fn is_broken(&self) -> bool {
        self.broken
    }

    /// Notes, while the UI is built, that glass at `rect` (points) will draw in pass `pass`,
    /// so `paint` can share one capture between glass close together on Quality::Mobile.
    pub(crate) fn plan(&mut self, pass: u64, rect: Rect, mat: &Material) {
        let _ = (pass, rect, mat);
    }

    /// Draws the glass at `rect` (points) with corners of `radius` points, from inside its
    /// egui_glow paint callback.
    pub(crate) fn paint(&mut self, info: &PaintCallbackInfo, painter: &egui_glow::Painter, pass: u64, rect: Rect, radius: f32, mat: &Material) {
        let _ = (info, painter, pass, rect, radius, mat, &self.gl);
    }
}
