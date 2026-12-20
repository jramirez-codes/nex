//! Writes PNGs of nex's Liquid Glass look without a display, so it can be seen and tuned on a
//! headless machine: egui, egui_glow and egui-glass draw into an offscreen EGL pbuffer (Mesa's
//! surfaceless platform), and the see-through result is put over a stand-in wallpaper on the
//! CPU, which also does the blur the OS would.
//!
//! ```sh
//! cargo run -p egui-glass --example snapshot -- <out-dir> [scene]
//! ```
//!
//! Every scene is written twice, `<scene>-desktop.png` (OpenGL 3.3, `Quality::Desktop`) and
//! `<scene>-phone.png` (OpenGL ES 3.0, `Quality::Mobile`): `scene1` (panes over a blurred
//! wallpaper), `scene2` (over a busy, sharp one), `scene3` (the keyboard lens),
//! `glide` (a tab switch frozen mid-glide: two sheets with glass notices, moved and faded) and
//! `before-scene1` (the look before panes were glass).
//!
//! The file, top to bottom: EGL setup, drawing one frame, the wallpapers and compositing, the
//! scenes, PNG writing and the command line.

use std::error::Error;
use std::ffi::c_void;
use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use egui::{Align2, Color32, Context, FontId, Painter, Pos2, Rect, Shadow, Stroke, StrokeKind, Vec2, pos2, vec2};
use egui_glass::Material;
use glow::HasContext as _;
use khronos_egl as egl;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

// ---- EGL ------------------------------------------------------------------------------------

type Egl = egl::DynamicInstance<egl::EGL1_4>;

/// `EGL_PLATFORM_SURFACELESS_MESA`: a display with no window system.
const PLATFORM_SURFACELESS: egl::Enum = 0x31DD;

/// Which GL the scene runs on, which picks egui-glass's quality.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Api {
    /// OpenGL 3.3 core.
    Desktop,
    /// OpenGL ES 3.0, as on Android.
    Es,
}

/// A current GL context drawing to a pbuffer of one size. Dropping it releases it.
struct Offscreen {
    egl: Egl,
    display: egl::Display,
    surface: egl::Surface,
    context: egl::Context,
    gl: Arc<glow::Context>,
}

fn load_egl() -> Result<Egl> {
    // SAFETY: the system's libEGL follows the EGL API.
    unsafe { Egl::load_required() }.map_err(|e| format!("no EGL: install libegl-mesa0 ({e})").into())
}

/// The surfaceless display, through EGL 1.5 or else the `EXT` entry point of 1.4.
fn surfaceless_display(egl: &Egl) -> Result<egl::Display> {
    if let Some(v15) = egl.upcast::<egl::EGL1_5>() {
        // SAFETY: the surfaceless platform takes the default display.
        return Ok(unsafe { v15.get_platform_display(PLATFORM_SURFACELESS, egl::DEFAULT_DISPLAY, &[egl::ATTRIB_NONE]) }?);
    }
    type GetPlatformDisplay = extern "system" fn(egl::Enum, *mut c_void, *const egl::Int) -> *mut c_void;
    let address = egl.get_proc_address("eglGetPlatformDisplayEXT").ok_or("EGL is older than 1.5 and lacks EGL_EXT_platform_base")?;
    // SAFETY: this is the signature `eglGetPlatformDisplayEXT` has.
    let get: GetPlatformDisplay = unsafe { std::mem::transmute::<extern "system" fn(), GetPlatformDisplay>(address) };
    let display = get(PLATFORM_SURFACELESS, std::ptr::null_mut(), std::ptr::null());
    if display.is_null() {
        return Err("EGL has no surfaceless display".into());
    }
    // SAFETY: a non-null display that EGL just returned.
    Ok(unsafe { egl::Display::from_ptr(display) })
}

impl Offscreen {
    fn new(api: Api, [width, height]: [u32; 2]) -> Result<Self> {
        let egl = load_egl()?;
        let display = surfaceless_display(&egl)?;
        egl.initialize(display).map_err(|e| format!("no EGL: install libegl-mesa0 (initializing failed: {e})"))?;
        let (renderable, bind) = match api {
            Api::Desktop => (egl::OPENGL_BIT, egl::OPENGL_API),
            Api::Es => (egl::OPENGL_ES3_BIT, egl::OPENGL_ES_API),
        };
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    egl::PBUFFER_BIT,
                    egl::RENDERABLE_TYPE,
                    renderable,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::ALPHA_SIZE,
                    8,
                    egl::NONE,
                ],
            )?
            .ok_or("EGL has no RGBA 8888 pbuffer config")?;
        egl.bind_api(bind)?;
        let attributes: &[egl::Int] = match api {
            Api::Desktop => &[
                egl::CONTEXT_MAJOR_VERSION,
                3,
                egl::CONTEXT_MINOR_VERSION,
                3,
                egl::CONTEXT_OPENGL_PROFILE_MASK,
                egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
                egl::NONE,
            ],
            Api::Es => &[egl::CONTEXT_MAJOR_VERSION, 3, egl::CONTEXT_MINOR_VERSION, 0, egl::NONE],
        };
        let context = egl.create_context(display, config, None, attributes)?;
        let size = [egl::WIDTH, i32::try_from(width)?, egl::HEIGHT, i32::try_from(height)?, egl::NONE];
        let surface = egl.create_pbuffer_surface(display, config, &size)?;
        egl.make_current(display, Some(surface), Some(surface), Some(context))?;
        // SAFETY: the context is current, and EGL's addresses are for it.
        let gl = unsafe { glow::Context::from_loader_function(|name| egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const c_void)) };
        Ok(Self { egl, display, surface, context, gl: Arc::new(gl) })
    }
}

impl Drop for Offscreen {
    fn drop(&mut self) {
        // Nothing to do about a failure while tearing down. The display is shared, so it
        // isn't terminated.
        let _ = self.egl.make_current(self.display, None, None, None);
        let _ = self.egl.destroy_surface(self.display, self.surface);
        let _ = self.egl.destroy_context(self.display, self.context);
    }
}

// ---- One frame ------------------------------------------------------------------------------

/// A screen to draw for.
#[derive(Clone, Copy)]
struct Device {
    name: &'static str,
    api: Api,
    points: [f32; 2],
    ppp: f32,
    /// The OS's wallpaper blur, in pixels.
    blur: usize,
}

const DEVICES: [Device; 2] = [
    Device { name: "desktop", api: Api::Desktop, points: [1280.0, 800.0], ppp: 1.0, blur: 24 },
    Device { name: "phone", api: Api::Es, points: [412.0, 915.0], ppp: 2.6, blur: 40 },
];

impl Device {
    fn pixels(&self) -> [u32; 2] {
        self.points.map(|v| (v * self.ppp).round() as u32)
    }
}

/// Draws `scene` with egui and returns the window's pixels, top row first, premultiplied.
fn render(device: &Device, scene: fn(&Painter, Rect)) -> Result<Image> {
    let [width, height] = device.pixels();
    let target = Offscreen::new(device.api, [width, height])?;
    let gl = &target.gl;
    let ctx = Context::default();
    egui_glass::install(&ctx, Some(gl.clone()));
    let mut painter = egui_glow::Painter::new(gl.clone(), "", None, true)?;

    let screen = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32) / device.ppp);
    let mut input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
    input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(device.ppp);
    let run = |ctx: &Context| scene(&ctx.layer_painter(egui::LayerId::background()), screen);
    // egui lays text out on the first pass; its font textures are still needed.
    let first = ctx.run(input.clone(), run);
    let mut textures = first.textures_delta;
    let second = ctx.run(input, run);
    textures.append(second.textures_delta);
    let primitives = ctx.tessellate(second.shapes, second.pixels_per_point);

    painter.clear([width, height], [0.0; 4]);
    painter.paint_and_update_textures([width, height], second.pixels_per_point, &primitives, &textures);
    // Glass that failed would have drawn the flat fallback without a word.
    let glass = egui_glass::is_active(&ctx);

    let mut pixels = vec![0; width as usize * height as usize * 4];
    // SAFETY: the context is current and `pixels` holds the whole RGBA image.
    let error = unsafe {
        gl.finish();
        gl.read_pixels(0, 0, width as i32, height as i32, glow::RGBA, glow::UNSIGNED_BYTE, glow::PixelPackData::Slice(Some(&mut pixels)));
        gl.get_error()
    };
    painter.destroy();
    if !glass {
        return Err("egui-glass could not draw glass here (it fell back to the flat look)".into());
    }
    if error != glow::NO_ERROR {
        return Err(format!("GL error {error:#x}").into());
    }
    let mut image = Image { width: width as usize, height: height as usize, rgba: pixels };
    image.flip_rows();
    Ok(image)
}

// ---- Wallpapers and compositing -------------------------------------------------------------

/// RGBA pixels, top row first.
struct Image {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Image {
    fn filled(width: usize, height: usize, color: [u8; 3]) -> Self {
        let [r, g, b] = color;
        Self { width, height, rgba: [r, g, b, 255].repeat(width * height) }
    }

    /// GL reads bottom row first.
    fn flip_rows(&mut self) {
        let row = self.width * 4;
        for y in 0..self.height / 2 {
            let (top, bottom) = self.rgba.split_at_mut((self.height - 1 - y) * row);
            top[y * row..(y + 1) * row].swap_with_slice(&mut bottom[..row]);
        }
    }

    /// Mixes `color` into the pixel at (x, y) by `alpha` (0..1); outside the image, nothing.
    fn mix(&mut self, x: i64, y: i64, color: [u8; 3], alpha: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 4;
        for (old, new) in self.rgba[at..at + 3].iter_mut().zip(color) {
            *old = (*old as f32 + (new as f32 - *old as f32) * alpha.clamp(0.0, 1.0)).round() as u8;
        }
    }
}

/// A diagonal gradient with large soft blobs of saturated color.
fn colorful(width: usize, height: usize) -> Image {
    /// Center (fractions of the image), radius (fraction of the longer side) and color.
    const BLOBS: [([f32; 2], f32, [f32; 3]); 7] = [
        ([0.15, 0.20], 0.34, [235.0, 40.0, 160.0]),
        ([0.80, 0.15], 0.30, [255.0, 140.0, 20.0]),
        ([0.55, 0.45], 0.28, [0.0, 190.0, 180.0]),
        ([0.20, 0.80], 0.34, [30.0, 90.0, 240.0]),
        ([0.85, 0.75], 0.32, [250.0, 215.0, 40.0]),
        ([0.50, 0.95], 0.24, [230.0, 50.0, 140.0]),
        ([0.05, 0.50], 0.20, [0.0, 200.0, 210.0]),
    ];
    let mut image = Image::filled(width, height, [0; 3]);
    let long = width.max(height) as f32;
    for (i, pixel) in image.rgba.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i % width) as f32, (i / width) as f32);
        let t = (x / width as f32 + y / height as f32) * 0.5;
        let (from, to) = ([50.0, 20.0, 110.0], [20.0, 130.0, 170.0]);
        let mut color: [f32; 3] = std::array::from_fn(|c| from[c] + (to[c] - from[c]) * t);
        for (center, radius, blob) in BLOBS {
            let d = (x - center[0] * width as f32).hypot(y - center[1] * height as f32) / (radius * long);
            // Solid in the middle, gone at the radius.
            let s = ((1.0 - d) * 1.6).clamp(0.0, 1.0);
            let a = s * s * (3.0 - 2.0 * s);
            for (value, target) in color.iter_mut().zip(blob) {
                *value += (target - *value) * a;
            }
        }
        for (out, value) in pixel.iter_mut().zip(color) {
            *out = value.round() as u8;
        }
    }
    image
}

/// A xorshift generator, so the wallpaper is the same every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// A dark base under many small bright shapes: the worst case for reading text over it.
fn dark_busy(width: usize, height: usize) -> Image {
    const COLORS: [[u8; 3]; 6] = [[255, 255, 255], [255, 80, 80], [90, 255, 130], [80, 190, 255], [255, 220, 60], [240, 100, 255]];
    let mut image = Image::filled(width, height, [14, 14, 20]);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..width * height / 1400 {
        let (x, y) = (rng.below(width) as i64, rng.below(height) as i64);
        let color = COLORS[rng.below(COLORS.len())];
        match rng.below(3) {
            // A thin line.
            0 => {
                let (dx, dy) = (rng.below(3) as i64 - 1, rng.below(2) as i64);
                let (dx, dy) = if dx == 0 && dy == 0 { (1, 0) } else { (dx, dy) };
                for i in 0..10 + rng.below(40) as i64 {
                    image.mix(x + i * dx, y + i * dy, color, 1.0);
                }
            }
            // A dot.
            1 => {
                let r = 2 + rng.below(4) as i64;
                for oy in -r..=r {
                    for ox in -r..=r {
                        if ox * ox + oy * oy <= r * r {
                            image.mix(x + ox, y + oy, color, 1.0);
                        }
                    }
                }
            }
            // A small rectangle.
            _ => {
                let (w, h) = (3 + rng.below(14) as i64, 3 + rng.below(10) as i64);
                for oy in 0..h {
                    for ox in 0..w {
                        image.mix(x + ox, y + oy, color, 1.0);
                    }
                }
            }
        }
    }
    image
}

/// Averages each pixel with `radius` neighbours either side along one axis: `count` lines of
/// `len` pixels, `line` pixels apart, their pixels `step` apart. Edges repeat.
fn box_pass(src: &[u8], dst: &mut [u8], [count, len, line, step]: [usize; 4], radius: usize) {
    let window = (2 * radius + 1) as u32;
    for n in 0..count {
        for c in 0..4 {
            let at = |i: usize| (n * line + i.min(len - 1) * step) * 4 + c;
            let mut sum: u32 = (0..=2 * radius).map(|i| src[at(i.saturating_sub(radius))] as u32).sum();
            for i in 0..len {
                dst[at(i)] = ((sum + window / 2) / window) as u8;
                sum += src[at(i + radius + 1)] as u32;
                sum -= src[at(i.saturating_sub(radius))] as u32;
            }
        }
    }
}

/// The OS's blur: three box blurs, close to a Gaussian.
fn box_blur(image: &mut Image, radius: usize) {
    let (w, h) = (image.width, image.height);
    let mut other = image.rgba.clone();
    for _ in 0..3 {
        box_pass(&image.rgba, &mut other, [h, w, w, 1], radius);
        box_pass(&other, &mut image.rgba, [w, h, 1, w], radius);
    }
}

/// The premultiplied `window` over the opaque `wallpaper`, as the OS shows a see-through
/// window.
fn over(window: &Image, wallpaper: &mut Image) {
    for (top, under) in window.rgba.chunks_exact(4).zip(wallpaper.rgba.chunks_exact_mut(4)) {
        let through = 255 - top[3] as u32;
        for c in 0..3 {
            under[c] = (top[c] as u32 + (under[c] as u32 * through + 127) / 255).min(255) as u8;
        }
        under[3] = 255;
    }
}

// ---- Scenes ---------------------------------------------------------------------------------

const BG: Color32 = Color32::from_rgb(0x1f, 0x1b, 0x1e);
const OPACITY: f32 = 0.9;
const TEXT: Color32 = Color32::from_rgb(0xe6, 0xe1, 0xe4);
const DIM: Color32 = Color32::from_rgb(0xa9, 0xa1, 0xa7);
const GREEN: Color32 = Color32::from_rgb(0x8c, 0xd8, 0x7a);
const YELLOW: Color32 = Color32::from_rgb(0xf0, 0xc6, 0x5e);
const BLUE: Color32 = Color32::from_rgb(0x6c, 0xa8, 0xff);

/// The glass of a pane over the wallpaper. `bg` is the config's `background` color,
/// `opacity` its `background-opacity` (0..1), `blurred` whether the OS blurs the wallpaper,
/// `focus` 0 (unfocused) to 1 (focused; single panes count as focused).
fn pane_material(bg: Color32, opacity: f32, blurred: bool, focus: f32) -> Material {
    let focus = focus.clamp(0.0, 1.0);
    // Sharp wallpaper behind (no OS blur) needs a stronger tint to keep text readable.
    let base = if blurred { 0.35 + 0.40 * opacity } else { 0.60 + 0.38 * opacity };
    // Unfocused panes get a little more tint (what unfocused-split-opacity did).
    let a = (base + 0.10 * (1.0 - focus)).clamp(0.0, 0.98);
    Material {
        tint: Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), (a * 255.0).round() as u8),
        rim: Material::PANEL.rim * (0.7 + 0.5 * focus),
        ..Material::PANEL
    }
}

/// What draws the panes and chrome of scene 1.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Glass panes; `blurred` is whether the wallpaper behind them is.
    Glass { blurred: bool },
    /// nex before panes were glass.
    Before,
}

/// The lines of a terminal, as runs of colored text.
fn terminal_lines() -> Vec<Vec<(&'static str, Color32)>> {
    let prompt = |command: &'static str| vec![("user@host", GREEN), (" ~/src/nex", BLUE), (" $ ", DIM), (command, TEXT)];
    let file = |meta: &'static str, name: &'static str, color| vec![(meta, DIM), (name, color)];
    let commit = |hash: &'static str, subject: &'static str| vec![(hash, YELLOW), (subject, TEXT)];
    vec![
        prompt("ls -la"),
        vec![("total 184", TEXT)],
        file("drwxr-xr-x  9 user  4096 ", ".", BLUE),
        file("drwxr-xr-x  4 user  4096 ", "egui-glass", BLUE),
        file("drwxr-xr-x  3 user  4096 ", "nex-host", BLUE),
        file("drwxr-xr-x  8 user  4096 ", "src", BLUE),
        file("-rw-r--r--  1 user  5120 ", "Cargo.toml", TEXT),
        file("-rw-r--r--  1 user 98304 ", "Cargo.lock", TEXT),
        file("-rw-r--r--  1 user  7012 ", "README.md", TEXT),
        file("-rwxr-xr-x  1 user  2210 ", "install.sh", GREEN),
        prompt("cargo build"),
        vec![("   Compiling", GREEN), (" egui-glass v0.1.0", TEXT)],
        vec![("   Compiling", GREEN), (" nex v0.17.0", TEXT)],
        vec![("warning", YELLOW), (": unused variable: `frame`", TEXT)],
        vec![("  --> ", BLUE), ("src/app/mod.rs:214:9", TEXT)],
        vec![("    Finished", GREEN), (" `dev` profile in 12.41s", TEXT)],
        prompt("git log --oneline"),
        commit("49dc949 ", "Liquid Glass round 2, shared code"),
        commit("fb89a44 ", "egui-glass: share a capture less"),
        commit("3f2c9cc ", "egui-glass: no unused code"),
        commit("b3c30fc ", "Merge part 5"),
        commit("0de4b50 ", "Merge part 4"),
        prompt("█"),
    ]
}

/// A process name and lines of terminal text inside `rect`, clipped to it.
fn terminal(painter: &Painter, rect: Rect, process: &str) {
    let painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    painter.text(pos2(rect.left() + 14.0, rect.top() + 14.0), Align2::LEFT_CENTER, process, FontId::proportional(13.0), DIM);
    let line = Stroke::new(1.0, Color32::from_white_alpha(18));
    painter.line_segment([pos2(rect.left(), rect.top() + 28.0), pos2(rect.right(), rect.top() + 28.0)], line);
    let mut y = rect.top() + 34.0;
    // Repeated, so tall panes are full.
    for runs in terminal_lines().iter().cycle() {
        if y > rect.bottom() - 8.0 {
            break;
        }
        let mut x = rect.left() + 12.0;
        for &(text, color) in runs {
            x = painter.text(pos2(x, y), Align2::LEFT_TOP, text, FontId::monospace(13.0), color).right();
        }
        y += 17.0;
    }
}

fn pane(painter: &Painter, rect: Rect, look: Look, focused: bool, process: &str) {
    match look {
        Look::Glass { blurred } => {
            let focus = if focused { 1.0 } else { 0.0 };
            egui_glass::panel(painter, rect, 14.0, &pane_material(BG, OPACITY, blurred, focus));
        }
        Look::Before => {
            let shadow = Shadow { offset: [0, 3], blur: 16, color: Color32::from_black_alpha(70), ..Shadow::NONE };
            painter.add(shadow.as_shape(rect, 14.0));
            painter.rect_filled(rect, 14.0, Color32::from_rgba_unmultiplied(0x25, 0x21, 0x24, 230));
            let stroke = Stroke::new(1.0, Color32::from_white_alpha(if focused { 30 } else { 20 }));
            painter.rect_stroke(rect, 14.0, stroke, StrokeKind::Inside);
        }
    }
    terminal(painter, rect, process);
}

/// The tab pill, sidebar pill and toast.
fn control(painter: &Painter, rect: Rect, radius: f32, look: Look) {
    let mat = match look {
        // As nex's `paint::pill_material`: darker over a sharp wallpaper.
        Look::Glass { blurred: true } => Material::CONTROL,
        Look::Glass { blurred: false } => Material::CONTROL.tinted(Color32::from_black_alpha(200)),
        Look::Before => Material::REGULAR.tinted(Color32::from_black_alpha(56)),
    };
    egui_glass::paint(painter, rect, radius, &mat);
}

/// Title bar tabs, a sidebar, two panes and a toast.
fn window_scene(painter: &Painter, screen: Rect, look: Look) {
    const GAP: f32 = 10.0;
    const TITLE: f32 = 44.0;
    const SIDEBAR: f32 = 64.0;
    if look == Look::Before {
        painter.rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(0x18, 0x15, 0x17, 230));
    }

    let track_width = (screen.width() - 2.0 * GAP).min(480.0);
    let track = Rect::from_min_size(pos2(screen.center().x - track_width / 2.0, screen.top() + 7.0), vec2(track_width, 30.0));
    // As nex's `paint::track_fill`: the focused pane's tint.
    let track_fill = match look {
        Look::Glass { blurred } => pane_material(BG, OPACITY, blurred, 1.0).tint,
        Look::Before => Color32::from_black_alpha(70),
    };
    painter.rect_filled(track, track.height() / 2.0, track_fill);
    for (i, title) in ["nex — zsh", "cargo watch", "logs"].into_iter().enumerate() {
        let width = track.width() / 3.0;
        let tab = Rect::from_min_size(pos2(track.left() + i as f32 * width, track.top()), vec2(width, track.height())).shrink(2.0);
        if i == 0 {
            control(painter, tab, tab.height() / 2.0, look);
        }
        let color = if i == 0 { Color32::WHITE } else { DIM };
        painter.text(tab.center(), Align2::CENTER_CENTER, title, FontId::proportional(13.0), color);
    }

    let body = Rect::from_min_max(pos2(screen.left(), screen.top() + TITLE), screen.max);
    for (i, letter) in ["T", "F", "G", "S"].into_iter().enumerate() {
        let center = pos2(body.left() + SIDEBAR / 2.0, body.top() + 30.0 + i as f32 * 52.0);
        if i == 0 {
            control(painter, Rect::from_center_size(center, Vec2::splat(46.0)), 14.0, look);
        }
        painter.circle_filled(center, 15.0, Color32::from_black_alpha(if i == 0 { 70 } else { 120 }));
        painter.text(center, Align2::CENTER_CENTER, letter, FontId::proportional(14.0), Color32::WHITE);
    }

    let area = Rect::from_min_max(pos2(body.left() + SIDEBAR, body.top()), body.max - Vec2::splat(GAP));
    let (first, second) = if screen.width() > screen.height() {
        let w = (area.width() - GAP) / 2.0;
        (Rect::from_min_size(area.min, vec2(w, area.height())), Rect::from_min_max(pos2(area.right() - w, area.top()), area.max))
    } else {
        let h = (area.height() - GAP) / 2.0;
        (Rect::from_min_size(area.min, vec2(area.width(), h)), Rect::from_min_max(pos2(area.left(), area.bottom() - h), area.max))
    };
    pane(painter, first, look, true, "zsh");
    pane(painter, second, look, false, "cargo");

    let toast = Rect::from_center_size(pos2(screen.center().x, screen.bottom() - 52.0), vec2(170.0, 38.0));
    control(painter, toast, toast.height() / 2.0, look);
    painter.text(toast.center(), Align2::CENTER_CENTER, "Copied 3 lines", FontId::proportional(14.0), Color32::WHITE);
}

/// The keyboard button plain, armed and talking, over a pane of text.
fn lens_scene(painter: &Painter, screen: Rect) {
    let area = screen.shrink(10.0);
    pane(painter, area, Look::Glass { blurred: true }, true, "zsh");
    let states = [
        ("plain", Material::LENS),
        ("armed", Material::LENS.tinted(Color32::from_rgba_unmultiplied(0x6c, 0xa8, 0xff, 110))),
        ("talking", Material::LENS.tinted(Color32::from_rgba_unmultiplied(0xf2, 0x77, 0x7a, 120))),
    ];
    for (i, (caption, mat)) in states.into_iter().enumerate() {
        // At the left, where the listing is, so there is text under each lens to bend.
        let center = pos2(area.left() + 80.0 + i as f32 * 110.0, area.top() + 150.0);
        egui_glass::paint(painter, Rect::from_center_size(center, Vec2::splat(56.0)), 28.0, &mat);
        painter.text(center, Align2::CENTER_CENTER, "⌨", FontId::proportional(24.0), Color32::WHITE);
        let at = center + vec2(0.0, 44.0);
        let galley = painter.layout_no_wrap(caption.into(), FontId::proportional(13.0), Color32::WHITE);
        let back = Align2::CENTER_CENTER.anchor_size(at, galley.size()).expand2(vec2(8.0, 3.0));
        painter.rect_filled(back, back.height() / 2.0, Color32::from_black_alpha(200));
        painter.text(at, Align2::CENTER_CENTER, caption, FontId::proportional(13.0), Color32::WHITE);
    }
}

/// One sheet of the glide scene: a glass notice card with text, and three opaque agent cards.
fn sheet(painter: &Painter, area: Rect, title: &str, accent: Color32, notice_drop: f32) {
    let inner = area.shrink(24.0);
    let card = Rect::from_min_size(inner.min + vec2(0.0, notice_drop), vec2(inner.width(), 72.0));
    egui_glass::paint(painter, card, 14.0, &Material::REGULAR);
    painter.text(card.min + vec2(16.0, 22.0), Align2::LEFT_CENTER, title, FontId::proportional(16.0), TEXT);
    painter.text(card.min + vec2(16.0, 48.0), Align2::LEFT_CENTER, "A notice on glass, mid-glide", FontId::proportional(13.0), DIM);
    for i in 0..3 {
        let top = card.bottom() + 16.0 + i as f32 * 64.0;
        let rect = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 52.0));
        painter.rect_filled(rect, 10.0, BG);
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(5.0, rect.height())).shrink2(vec2(0.0, 6.0)), 2.0, accent);
        painter.text(rect.left_center() + vec2(18.0, 0.0), Align2::LEFT_CENTER, format!("{title} agent {}", i + 1), FontId::proportional(14.0), TEXT);
    }
}

/// A tab switch frozen mid-glide: the old sheet and the new one, each moved and faded as the
/// app's glide transition does.
fn glide_scene(painter: &Painter, screen: Rect) {
    use egui::emath::TSTransform;
    use egui::epaint::shape_transform::adjust_colors;

    let area = screen.shrink(10.0);
    pane(painter, area, Look::Glass { blurred: true }, true, "zsh");
    let ctx = painter.ctx();
    let layer = painter.layer_id();
    let sheets = [("Old tab", BLUE, 0.0, vec2(-48.0, 0.0), 0.45), ("New tab", GREEN, 140.0, vec2(56.0, 0.0), 0.6)];
    for (title, accent, drop, offset, alpha) in sheets {
        let start = painter.add(egui::Shape::Noop);
        sheet(painter, area, title, accent, drop);
        let end = painter.add(egui::Shape::Noop);
        ctx.graphics_mut(move |g| {
            let list = g.entry(layer);
            list.transform_range(start, end, TSTransform::from_translation(offset));
            for i in start.0..end.0 {
                list.mutate_shape(egui::layers::ShapeIdx(i), move |cs| {
                    adjust_colors(&mut cs.shape, move |c| {
                        if *c != Color32::PLACEHOLDER {
                            *c = c.gamma_multiply(alpha);
                        }
                    });
                    egui_glass::restyle(&mut cs.shape, alpha);
                    cs.clip_rect = cs.clip_rect.intersect(area);
                });
            }
        });
    }
}

#[derive(Clone, Copy)]
struct Scene {
    name: &'static str,
    wallpaper: fn(usize, usize) -> Image,
    blurred: bool,
    draw: fn(&Painter, Rect),
}

const SCENES: [Scene; 5] = [
    Scene { name: "scene1", wallpaper: colorful, blurred: true, draw: |p, r| window_scene(p, r, Look::Glass { blurred: true }) },
    Scene { name: "scene2", wallpaper: dark_busy, blurred: false, draw: |p, r| window_scene(p, r, Look::Glass { blurred: false }) },
    Scene { name: "scene3", wallpaper: colorful, blurred: true, draw: lens_scene },
    Scene { name: "glide", wallpaper: colorful, blurred: true, draw: glide_scene },
    Scene { name: "before-scene1", wallpaper: colorful, blurred: false, draw: |p, r| window_scene(p, r, Look::Before) },
];

// ---- Writing and the command line -----------------------------------------------------------

fn write_png(path: &Path, image: &Image) -> Result<()> {
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(path)?), image.width as u32, image.height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&image.rgba)?;
    writer.finish()?;
    Ok(())
}

fn run(out: &Path, only: Option<&str>) -> Result<()> {
    let scenes: Vec<Scene> = SCENES.into_iter().filter(|s| only.is_none_or(|name| name == s.name)).collect();
    if scenes.is_empty() {
        let names = SCENES.map(|s| s.name).join(", ");
        return Err(format!("no scene '{}'; the scenes are {names}", only.unwrap_or_default()).into());
    }
    fs::create_dir_all(out)?;
    for scene in scenes {
        for device in &DEVICES {
            let window = render(device, scene.draw)?;
            let mut image = (scene.wallpaper)(window.width, window.height);
            if scene.blurred {
                box_blur(&mut image, device.blur);
            }
            over(&window, &mut image);
            let path = out.join(format!("{}-{}.png", scene.name, device.name));
            write_png(&path, &image)?;
            println!("{}", path.display());
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(out) = args.next().map(PathBuf::from) else {
        eprintln!("usage: snapshot <out-dir> [scene]");
        return ExitCode::FAILURE;
    };
    match run(&out, args.next().as_deref()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("snapshot: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurring_one_color_changes_nothing() {
        let mut image = Image::filled(37, 23, [200, 90, 17]);
        let before = image.rgba.clone();
        box_blur(&mut image, 9);
        assert_eq!(image.rgba, before);
    }

    #[test]
    fn blur_spreads_a_dot() {
        let mut image = Image::filled(21, 21, [0; 3]);
        image.mix(10, 10, [255; 3], 1.0);
        box_blur(&mut image, 2);
        let at = |x: usize, y: usize| image.rgba[(y * 21 + x) * 4];
        assert!(at(10, 10) < 255 && at(12, 10) > 0 && at(10, 12) > 0);
        assert_eq!(at(0, 0), 0);
    }

    #[test]
    fn over_keeps_opaque_pixels_and_shows_through_clear_ones() {
        let window = Image { width: 2, height: 1, rgba: vec![10, 20, 30, 255, 0, 0, 0, 0] };
        let mut wallpaper = Image::filled(2, 1, [100, 150, 200]);
        over(&window, &mut wallpaper);
        assert_eq!(wallpaper.rgba, [10, 20, 30, 255, 100, 150, 200, 255]);
    }

    #[test]
    fn rows_flip() {
        let mut image = Image { width: 1, height: 3, rgba: vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3] };
        image.flip_rows();
        assert_eq!(image.rgba, [3, 3, 3, 3, 2, 2, 2, 2, 1, 1, 1, 1]);
    }

    #[test]
    fn wallpapers_are_the_same_every_time() {
        for make in [colorful, dark_busy] {
            assert_eq!(make(160, 100).rgba, make(160, 100).rgba);
        }
    }
}
