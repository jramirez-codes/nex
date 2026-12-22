//! The devices drawn for, and the egui + glow session that draws one device's frames offscreen.

use egui::{Context, Painter, Pos2, Rect, vec2};
use glow::HasContext as _;

use crate::Result;
use crate::image::Image;
use crate::offscreen::{Api, Offscreen};

/// A screen to draw for.
#[derive(Clone, Copy)]
pub(crate) struct Device {
    pub(crate) name: &'static str,
    api: Api,
    points: [f32; 2],
    ppp: f32,
    /// The OS's wallpaper blur, in pixels.
    pub(crate) blur: usize,
}

pub(crate) const DEVICES: [Device; 2] = [
    Device { name: "desktop", api: Api::Desktop, points: [1280.0, 800.0], ppp: 1.0, blur: 24 },
    Device { name: "phone", api: Api::Es, points: [412.0, 915.0], ppp: 2.6, blur: 40 },
];

impl Device {
    /// Whether glass painted back to back shares one capture here (`Quality::Mobile`, which
    /// OpenGL ES gets).
    pub(crate) fn shares_captures(&self) -> bool {
        matches!(self.api, Api::Es)
    }

    fn pixels(&self) -> [u32; 2] {
        self.points.map(|v| (v * self.ppp).round() as u32)
    }
}

/// One GL context and egui context that draw frames one after another, as the app does.
pub(crate) struct Session {
    target: Offscreen,
    pub(crate) ctx: Context,
    painter: egui_glow::Painter,
    input: egui::RawInput,
    /// Textures egui asked for in frames that were not painted yet.
    textures: egui::TexturesDelta,
    size: [u32; 2],
    screen: Rect,
}

impl Session {
    pub(crate) fn new(device: &Device) -> Result<Self> {
        let size = device.pixels();
        let [width, height] = size;
        let target = Offscreen::new(device.api, size)?;
        let gl = &target.gl;
        let ctx = Context::default();
        egui_glass::install(&ctx, Some(gl.clone()));
        let painter = egui_glow::Painter::new(gl.clone(), "", None, true)?;

        let screen = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32) / device.ppp);
        let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(device.ppp);
        Ok(Self { target, ctx, painter, input, textures: egui::TexturesDelta::default(), size, screen })
    }

    /// Runs a frame without painting it (egui lays text out on the first pass; its font textures
    /// are still needed, so they are kept for the next paint).
    pub(crate) fn pass(&mut self, draw: impl Fn(&Painter, Rect)) {
        // egui-glass may touch GL while laying out; a failure shows up when painting.
        let _ = self.target.make_current();
        let screen = self.screen;
        let output = self.ctx.run(self.input.clone(), |ctx| draw(&ctx.layer_painter(egui::LayerId::background()), screen));
        self.textures.append(output.textures_delta);
    }

    /// Runs a frame and paints it.
    pub(crate) fn paint(&mut self, draw: impl Fn(&Painter, Rect)) -> Result<()> {
        self.target.make_current()?;
        let screen = self.screen;
        let output = self.ctx.run(self.input.clone(), |ctx| draw(&ctx.layer_painter(egui::LayerId::background()), screen));
        self.textures.append(output.textures_delta);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        self.painter.clear(self.size, [0.0; 4]);
        self.painter.paint_and_update_textures(self.size, output.pixels_per_point, &primitives, &self.textures);
        self.textures = egui::TexturesDelta::default();
        // SAFETY: the context is current.
        unsafe { self.target.gl.finish() };
        Ok(())
    }

    /// The window's pixels, top row first, premultiplied.
    pub(crate) fn read(&self) -> Result<Image> {
        self.target.make_current()?;
        let [width, height] = self.size;
        let gl = &self.target.gl;
        let mut pixels = vec![0; width as usize * height as usize * 4];
        // SAFETY: the context is current and `pixels` holds the whole RGBA image.
        let error = unsafe {
            gl.read_pixels(0, 0, width as i32, height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
            gl.get_error()
        };
        if error != glow::NO_ERROR {
            return Err(format!("GL error {error:#x}").into());
        }
        let mut image = Image { width: width as usize, height: height as usize, rgba: pixels };
        image.flip_rows();
        Ok(image)
    }

    pub(crate) fn stats(&self) -> egui_glass::Stats {
        egui_glass::stats(&self.ctx).unwrap_or_default()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Nothing to do about a failure while tearing down.
        let _ = self.target.make_current();
        self.painter.destroy();
    }
}

/// Draws `scene` at time `t` with egui and returns the window's pixels, top row first, premultiplied.
pub(crate) fn render(device: &Device, scene: fn(&Painter, Rect, f32), t: f32) -> Result<Image> {
    let mut session = Session::new(device)?;
    let draw = |p: &Painter, r: Rect| scene(p, r, t);
    session.pass(draw);
    session.paint(draw)?;
    // Glass that failed would have drawn the flat fallback without a word.
    if !egui_glass::is_active(&session.ctx) {
        return Err("egui-glass could not draw glass here (it fell back to the flat look)".into());
    }
    session.read()
}
