//! The GL renderer (egui_glow): per glass callback it captures the region behind the glass,
//! blurs it into a chain of half-size levels and draws the glass over it.
//!
//! In the paint callback [`Renderer::paint`] blits the region the glass reads
//! ([`geometry::capture_region`]) from the framebuffer into level 0, halves it level by level
//! with the blur shader, then draws one quad over the callback's rect with the glass shader,
//! which samples the levels.
//!
//! Captures are kept across frames: [`cache`] holds one blurred chain per glass region while
//! [`crate::backdrop::Tracker`]'s snapshot of what is behind the glass stays equal, so an
//! unchanged backdrop is drawn from its chain without capturing again. A changed snapshot
//! recaptures into the same chain. Where the tracker can't vouch for the backdrop (`None`), the
//! glass captures into the renderer's scratch chain as it always did, and a capture of the same
//! region in the same pass is reused there. Entries not drawn from for a frame are freed. The GL
//! programs are compiled on the first glass paint, not when the renderer is made. A region is
//! admitted to the cache only when seen in two frames in a row; glass that moves (a region not
//! seen the frame before) captures into the scratch chain as before, without allocating. The
//! scratch chain's textures only grow, as on main.
//!
//! [`Quality`] sets the chain's length and the capture's resolution. On `Mobile` (OpenGL ES)
//! the capture is half size, and glass close together that is painted one right after another
//! in the same layer shares one capture: [`Renderer::plan`] collects the pass's glass, with
//! where in its layer each goes, while the UI is built, and [`share_runs`] groups them. Glass
//! with anything painted between them never shares, so no capture misses what it should show.
//!
//! A lost GL context shows as a painter with another `Arc<glow::Context>`: the old objects are
//! forgotten without deleting them (their handles belong to the dead context) and rebuilt on
//! the new one. eframe 0.33 keeps the same context across suspend and resume on Android, so
//! this is the only case to handle and the windowing code needs no hook. If rebuilding fails
//! the renderer is broken and glass draws the fallback.
//!
//! A multisampled window framebuffer can't be blitted this way: building checks for one, and
//! the first capture on each context is checked for GL errors. Either failure, or any capture
//! error later, marks the renderer broken, and glass draws the fallback.
//!
//! Files: `mod.rs` the renderer and its passes, `cache.rs` the cross-frame capture cache, `program.rs` compiling the shaders,
//! `targets.rs` the chain's textures and framebuffers, `shaders/` the GLSL.

mod cache;
mod program;
mod targets;

use std::sync::{Arc, Mutex};

use egui::{PaintCallbackInfo, Rect};
use egui_glow::ShaderVersion;
use glow::HasContext as _;

use crate::backdrop::{Snapshot, Tracker};
use crate::geometry::{self, PxRect};
use crate::material::Material;
use crate::{Quality, Slot, Stats};
use cache::{Cache, Entry, Key, Lookup};
use targets::Target;

/// The shaders, without their `#version` line (see [`version_line`]).
pub(crate) const QUAD_VERT: &str = include_str!("shaders/quad.vert");
pub(crate) const BLUR_FRAG: &str = include_str!("shaders/blur.frag");
pub(crate) const GLASS_FRAG: &str = include_str!("shaders/glass.frag");

/// The `#version` line the shaders get for `version`, on a driver whose
/// `SHADING_LANGUAGE_VERSION` is `glsl`; `None` where glass can't draw (GLES 2, GL 2.1).
pub(crate) fn version_line(version: ShaderVersion, glsl: &str) -> Option<&'static str> {
    match version {
        ShaderVersion::Es300 => Some("#version 300 es\n"),
        // egui_glow calls everything from GLSL 1.40 up `Gl140`. The shaders are valid 1.40.
        ShaderVersion::Gl140 => Some(match glsl_version(glsl) {
            Some(v) if v >= (3, 30) => "#version 330 core\n",
            Some(v) if v >= (1, 50) => "#version 150\n",
            _ => "#version 140\n",
        }),
        ShaderVersion::Es100 | ShaderVersion::Gl120 => None,
    }
}

/// The major and minor version in a `SHADING_LANGUAGE_VERSION` string, such as
/// `"4.60 NVIDIA"` or `"OpenGL ES GLSL ES 3.00"`.
fn glsl_version(s: &str) -> Option<(u32, u32)> {
    let from = &s[s.find(|c: char| c.is_ascii_digit())?..];
    let (major, rest) = from.split_once('.')?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    Some((major.parse().ok()?, rest[..end].parse().ok()?))
}

/// The most chain levels the glass shader samples (`u_l0`..`u_l5`).
const MAX_LEVELS: usize = 6;

/// How close (points) two glasses come before `Mobile` captures them together.
const MERGE_GAP: f32 = 32.0;

/// Corners of the quad covering the whole viewport, in normalized device coordinates.
const FULL_QUAD: [f32; 4] = [-1.0, -1.0, 1.0, 1.0];

struct BlurProgram {
    program: glow::Program,
    quad: Option<glow::UniformLocation>,
    src: Option<glow::UniformLocation>,
    texel: Option<glow::UniformLocation>,
    src_scale: Option<glow::UniformLocation>,
}

struct GlassProgram {
    program: glow::Program,
    quad: Option<glow::UniformLocation>,
    params: Option<glow::UniformLocation>,
    shape0: Option<glow::UniformLocation>,
    shape1: Option<glow::UniformLocation>,
    region: Option<glow::UniformLocation>,
    levels: Option<glow::UniformLocation>,
    samplers: [Option<glow::UniformLocation>; MAX_LEVELS],
    uv_scale: Option<glow::UniformLocation>,
    texel_size: Option<glow::UniformLocation>,
    level0_scale: Option<glow::UniformLocation>,
    mobile: Option<glow::UniformLocation>,
}

/// The programs the renderer draws with on one GL context.
struct Programs {
    blur: BlurProgram,
    glass: GlassProgram,
    /// Empty: the quads have no vertex attributes, but core profiles need one bound.
    vao: glow::VertexArray,
}

/// Everything the renderer holds on one GL context.
struct Objects {
    programs: Programs,
    /// The scratch chain, level 0 (the capture) first: where a capture goes that the cache
    /// doesn't keep.
    chain: Vec<Target>,
}

impl Objects {
    /// On failure, what was already created stays with the context; this happens at most once
    /// per context.
    fn new(gl: &glow::Context, version: &str, quality: Quality) -> Result<Self, String> {
        let blur = program::link(gl, version, QUAD_VERT, BLUR_FRAG)?;
        let glass = program::link(gl, version, QUAD_VERT, GLASS_FRAG)?;
        // SAFETY: `gl` is the current context and both programs were just linked on it.
        let (blur, glass, vao) = unsafe {
            let blur_at = |name: &str| gl.get_uniform_location(blur, name);
            let glass_at = |name: &str| gl.get_uniform_location(glass, name);
            let blur = BlurProgram {
                program: blur,
                quad: blur_at("u_quad"),
                src: blur_at("u_src"),
                texel: blur_at("u_texel"),
                src_scale: blur_at("u_src_scale"),
            };
            let glass = GlassProgram {
                program: glass,
                quad: glass_at("u_quad"),
                params: glass_at("u_params"),
                shape0: glass_at("u_shape0"),
                shape1: glass_at("u_shape1"),
                region: glass_at("u_region"),
                levels: glass_at("u_levels"),
                samplers: std::array::from_fn(|i| glass_at(&format!("u_l{i}"))),
                uv_scale: glass_at("u_uv_scale"),
                texel_size: glass_at("u_texel_size"),
                level0_scale: glass_at("u_level0_scale"),
                mobile: glass_at("u_mobile"),
            };
            (blur, glass, gl.create_vertex_array()?)
        };
        let levels = (quality.blur_levels() as usize + 1).min(MAX_LEVELS);
        let chain = (0..levels).map(|_| Target::new(gl)).collect::<Result<_, _>>()?;
        Ok(Self { programs: Programs { blur, glass, vao }, chain })
    }
}

pub(crate) struct Renderer {
    gl: Arc<glow::Context>,
    /// To repaint with the fallback as soon as the renderer breaks.
    ctx: egui::Context,
    quality: Quality,
    /// The `#version` line the shaders get.
    line: &'static str,
    /// `None` until the first glass paint builds them (and again after a context loss).
    objects: Option<Objects>,
    /// Chains kept across frames, by the backdrop they were captured for.
    cache: Cache<Vec<Target>, Snapshot>,
    /// The frame (`Tracker::frame`) the cache was last evicted for.
    evicted: u64,
    /// The version of the scratch chain's capture (see `Tracker::painted`).
    scratch_version: u64,
    broken: bool,
    logged: bool,
    /// The pass being built and its glass.
    planned: (u64, Vec<(Rect, Material, Option<Slot>)>),
    /// The pass [`share_runs`] last ran for, and its result.
    runs: (u64, Vec<(usize, Option<PxRect>)>),
    /// The pass and run (its first glass) whose capture the scratch chain holds.
    last_capture: Option<(u64, usize)>,
    /// Whether the first capture on this context was checked for GL errors.
    checked: bool,
    /// The frame's shapes, to tell whether a glass's backdrop changed (see `crate::backdrop`).
    tracker: Arc<Mutex<Tracker>>,
    stats: Stats,
}

impl Renderer {
    /// A renderer for `gl`; `None` where glass can't draw (see [`version_line`]) or the window's
    /// framebuffer is multisampled (logged once). The programs are compiled on the first paint.
    pub(crate) fn new(gl: &Arc<glow::Context>, ctx: egui::Context, tracker: Arc<Mutex<Tracker>>) -> Option<Self> {
        match probe(gl)? {
            (quality, line, Ok(())) => Some(Self {
                gl: gl.clone(),
                ctx,
                quality,
                line,
                objects: None,
                cache: Cache::new(),
                evicted: 0,
                scratch_version: 0,
                broken: false,
                logged: false,
                planned: (0, Vec::new()),
                runs: (0, Vec::new()),
                last_capture: None,
                checked: false,
                tracker,
                stats: Stats::default(),
            }),
            (_, _, Err(err)) => {
                log::error!("egui-glass: {err}");
                None
            }
        }
    }

    /// Its counters (see [`Stats`]).
    pub(crate) fn stats(&self) -> Stats {
        self.stats
    }

    pub(crate) fn quality(&self) -> Quality {
        self.quality
    }

    /// True once building its GL objects has failed (logged once): callers draw the fallback.
    pub(crate) fn is_broken(&self) -> bool {
        self.broken
    }

    /// Notes, while the UI is built, that glass at `rect` (points) will draw in pass `pass`
    /// at `slot`, so `paint` can share one capture between glass painted one right after
    /// another on Quality::Mobile. Returns the number `paint` gets for it.
    pub(crate) fn plan(&mut self, pass: u64, rect: Rect, mat: &Material, slot: Option<Slot>) -> usize {
        if self.planned.0 != pass {
            self.planned = (pass, Vec::new());
        }
        self.planned.1.push((rect, *mat, slot));
        self.planned.1.len() - 1
    }

    /// Draws the glass at `rect` (points) with corners of `radius` points, from inside its
    /// egui_glow paint callback. `serial` is its call's (see `restyle::Call::serial`).
    /// `planned` is the pass it was planned in and what [`Renderer::plan`] returned for it;
    /// `None` (restyled glass) captures alone.
    #[allow(clippy::too_many_arguments)] // One glass callback's call: restyle.rs passes each part.
    pub(crate) fn paint(
        &mut self,
        info: &PaintCallbackInfo,
        painter: &egui_glow::Painter,
        serial: u64,
        planned: Option<(u64, usize)>,
        rect: Rect,
        radius: f32,
        mat: &Material,
    ) {
        if self.broken {
            return;
        }
        if !Arc::ptr_eq(painter.gl(), &self.gl) {
            self.rebuild(painter.gl());
            if self.broken {
                return;
            }
        }
        if self.objects.is_none() {
            match Objects::new(&self.gl, self.line, self.quality) {
                Ok(objects) => {
                    self.objects = Some(objects);
                    self.stats.built = true;
                }
                Err(err) => {
                    self.fail(&err);
                    return;
                }
            }
        }
        let ppp = info.pixels_per_point;
        let screen = info.screen_size_px;
        let Some(region) = geometry::capture_region(rect, mat, ppp, screen) else { return };
        // The capture this glass reads, and the key under which glass after it may reuse it.
        let (region, key) = match self.quality {
            Quality::Mobile => planned.and_then(|(pass, planned)| self.shared_region(pass, planned, rect, ppp, screen)).unwrap_or((region, None)),
            Quality::Desktop => (region, None),
        };
        let frame = self.tracker.lock().map_or(self.evicted, |t| t.frame());
        if frame != self.evicted {
            self.evicted = frame;
            for chain in self.cache.evict(frame) {
                delete_chain(&self.gl, chain);
            }
        }
        let Some(objects) = self.objects.as_mut() else { return };
        let Objects { programs, chain: scratch } = objects;
        let gl_arc = self.gl.clone();
        let gl = &*gl_arc;
        let quality = self.quality;
        let fbo = painter.intermediate_fbo();
        let size0 = match quality {
            Quality::Mobile => geometry::level_size([region.w, region.h], 1),
            Quality::Desktop => [region.w, region.h],
        };
        let sizes: Vec<[i32; 2]> =
            (0..scratch.len()).map(|level| if level == 0 { size0 } else { geometry::level_size(size0, level as u32) }).collect();

        // Where the chain this glass draws from comes from.
        let source: Result<Source, String> = 'pick: {
            if let Some(run) = key {
                // A glass of the run already drew from a capture this frame.
                if let Some(i) = self.cache.run_entry(run, frame) {
                    self.stats.reuses += 1;
                    note_painted(&self.tracker, serial, self.cache.entries[i].version);
                    break 'pick Ok(Source::Cache(i));
                }
                if self.last_capture == key {
                    self.stats.reuses += 1;
                    note_painted(&self.tracker, serial, self.scratch_version);
                    break 'pick Ok(Source::Scratch);
                }
            }
            // The 2 points are the blit's linear filter and the feathering.
            let area = geometry::region_points(region, ppp, screen[1] as i32).expand(2.0);
            let snapshot = self.tracker.lock().ok().and_then(|t| t.snapshot(serial, area));
            if let Some(snapshot) = snapshot {
                let ckey = Key { region, screen, ppp, levels: scratch.len() };
                match self.cache.lookup(&ckey, &snapshot, frame) {
                    Lookup::Hit(i) => {
                        let entry = &mut self.cache.entries[i];
                        entry.used = frame;
                        entry.run = key;
                        self.stats.reuses += 1;
                        note_painted(&self.tracker, serial, entry.version);
                        break 'pick Ok(Source::Cache(i));
                    }
                    Lookup::Stale(i) => {
                        let result = capture_checked(gl, programs, &mut self.cache.entries[i].chain, fbo, region, &sizes, &mut self.checked);
                        if let Err(err) = result {
                            delete_chain(gl, self.cache.entries.remove(i).chain);
                            break 'pick Err(err);
                        }
                        let version = self.cache.next_version();
                        let entry = &mut self.cache.entries[i];
                        (entry.snapshot, entry.version, entry.used, entry.run) = (snapshot, version, frame, key);
                        self.stats.captures += 1;
                        note_painted(&self.tracker, serial, version);
                        break 'pick Ok(Source::Cache(i));
                    }
                    Lookup::Miss => {
                        let mut chain = match (0..scratch.len()).map(|_| Target::new(gl)).collect::<Result<Vec<_>, _>>() {
                            Ok(chain) => chain,
                            Err(err) => break 'pick Err(err),
                        };
                        if let Err(err) = capture_checked(gl, programs, &mut chain, fbo, region, &sizes, &mut self.checked) {
                            delete_chain(gl, chain);
                            break 'pick Err(err);
                        }
                        let version = self.cache.next_version();
                        self.cache.entries.push(Entry { key: ckey, snapshot, chain, version, used: frame, run: key });
                        self.stats.captures += 1;
                        note_painted(&self.tracker, serial, version);
                        break 'pick Ok(Source::Cache(self.cache.entries.len() - 1));
                    }
                    Lookup::Scratch => {}
                }
            }
            if let Err(err) = capture_checked(gl, programs, scratch, fbo, region, &sizes, &mut self.checked) {
                break 'pick Err(err);
            }
            self.last_capture = key;
            self.scratch_version = self.cache.next_version();
            self.stats.captures += 1;
            note_painted(&self.tracker, serial, self.scratch_version);
            Ok(Source::Scratch)
        };
        let chain: &[Target] = match source {
            Ok(Source::Cache(i)) => &self.cache.entries[i].chain,
            Ok(Source::Scratch) => scratch,
            Err(err) => {
                // Glass that can't capture would draw nothing every frame: give the fallback.
                self.fail(&err);
                restore(gl, fbo, screen);
                return;
            }
        };
        let shape = Shape { rect, radius, ppp, screen };
        draw_glass(gl, programs, &GlassDraw { info, fbo, shape, mat, region, quality, sizes: &sizes, chain });
        restore(gl, fbo, screen);
    }

    /// Marks the renderer broken after `err` (logged once) and repaints with the fallback.
    fn fail(&mut self, err: &str) {
        self.last_capture = None;
        self.broken = true;
        self.ctx.request_repaint();
        if !self.logged {
            log::error!("egui-glass: {err}; drawing the flat fallback");
            self.logged = true;
        }
    }

    /// Moves to the context `gl` after the old one was lost; the next paint builds the
    /// programs on it.
    fn rebuild(&mut self, gl: &Arc<glow::Context>) {
        // Dropping the handles deletes nothing: they belong to the dead context.
        self.objects = None;
        drop(self.cache.clear());
        self.stats.built = false;
        self.last_capture = None;
        self.checked = false;
        self.gl = gl.clone();
        match probe(gl) {
            Some((quality, line, Ok(()))) => {
                self.quality = quality;
                self.line = line;
                return;
            }
            Some((_, _, Err(err))) if !self.logged => log::error!("egui-glass: {err}"),
            None if !self.logged => log::error!("egui-glass: the new GL context is too old for glass"),
            _ => {}
        }
        self.logged = true;
        self.broken = true;
        self.ctx.request_repaint();
    }

    /// The region of the run (see [`share_runs`]) that planned glass `planned` of `pass` is
    /// in, and its key: the pass and the run's first glass. `None` when it wasn't planned, or
    /// draws at `rect` away from where it was planned (moved since): the run's capture
    /// needn't hold what it reads there.
    fn shared_region(&mut self, pass: u64, planned: usize, rect: Rect, ppp: f32, screen: [u32; 2]) -> Option<(PxRect, Option<(u64, usize)>)> {
        if self.planned.0 != pass || self.planned.1.get(planned).is_none_or(|(at, ..)| *at != rect) {
            return None;
        }
        if self.runs.0 != pass || self.runs.1.len() != self.planned.1.len() {
            let entries: Vec<(Option<Slot>, Option<PxRect>)> =
                self.planned.1.iter().map(|(rect, mat, slot)| (*slot, geometry::capture_region(*rect, mat, ppp, screen))).collect();
            self.runs = (pass, share_runs(&entries, (MERGE_GAP * ppp) as i32));
        }
        let (start, region) = *self.runs.1.get(planned)?;
        Some((region?, Some((pass, start))))
    }
}

/// What `gl` is: its quality, the `#version` line and whether it can be captured from (the
/// `Err` says why not). `None` where glass can't draw. Compiles nothing.
fn probe(gl: &glow::Context) -> Option<(Quality, &'static str, Result<(), String>)> {
    let version = ShaderVersion::get(gl);
    // SAFETY: only queries a string of the current context.
    let glsl = unsafe { gl.get_parameter_string(glow::SHADING_LANGUAGE_VERSION) };
    let line = version_line(version, &glsl)?;
    let quality = if matches!(version, ShaderVersion::Es300) { Quality::Mobile } else { Quality::Desktop };
    // SAFETY: only queries the current context's bound framebuffer.
    let samples = unsafe { gl.get_parameter_i32(glow::SAMPLE_BUFFERS) };
    if samples > 0 {
        return Some((quality, line, Err("the window's framebuffer is multisampled, which glass can't capture".into())));
    }
    Some((quality, line, Ok(())))
}

/// Where a glass's chain is: entry `i` of the cache, or the scratch chain.
enum Source {
    Cache(usize),
    Scratch,
}

/// Tells the tracker glass `serial` drew from the capture `version`. A poisoned lock skips it.
fn note_painted(tracker: &Mutex<Tracker>, serial: u64, version: u64) {
    if let Ok(mut t) = tracker.lock() {
        t.painted(serial, version);
    }
}

fn delete_chain(gl: &glow::Context, chain: Vec<Target>) {
    for target in chain {
        target.delete(gl);
    }
}

/// For each planned glass (its slot and capture region), the first glass of the run it is
/// in and the run's region. A glass joins the run of the glass planned just before it when it
/// is painted right after that glass in the same layer, so nothing is drawn between them, and
/// its region comes within `gap` of the run's: then the run's one capture, taken at its first
/// glass, holds everything each of them reads. Every other glass starts a run of its own.
fn share_runs(planned: &[(Option<Slot>, Option<PxRect>)], gap: i32) -> Vec<(usize, Option<PxRect>)> {
    let mut runs: Vec<(usize, Option<PxRect>)> = Vec::with_capacity(planned.len());
    for (i, &(slot, region)) in planned.iter().enumerate() {
        let joined = i.checked_sub(1).and_then(|prev| {
            let (prev_slot, _) = planned[prev];
            let (start, run) = runs[prev];
            let (Some(a), Some(b), Some(run), Some(region)) = (prev_slot, slot, run, region) else { return None };
            if a.layer != b.layer || b.idx != a.idx + 1 {
                return None;
            }
            match geometry::merge_close(&[run, region], gap)[..] {
                [merged] => Some((start, merged)),
                _ => None,
            }
        });
        match joined {
            Some((start, merged)) => {
                for run in &mut runs[start..] {
                    run.1 = Some(merged);
                }
                runs.push((start, Some(merged)));
            }
            None => runs.push((i, region)),
        }
    }
    runs
}

/// The `u_uv_scale` and `u_texel_size` arrays for levels using `used` pixels of textures of
/// `textures` pixels. Slots past the last level repeat level 0's.
fn chain_uniforms(used: &[[i32; 2]], textures: &[[i32; 2]]) -> ([f32; 2 * MAX_LEVELS], [f32; 2 * MAX_LEVELS]) {
    let mut uv_scale = [0.0; 2 * MAX_LEVELS];
    let mut texel = [0.0; 2 * MAX_LEVELS];
    let levels = used.len().min(textures.len());
    for slot in 0..MAX_LEVELS {
        let level = if slot < levels { slot } else { 0 };
        let (Some(used), Some(texture)) = (used.get(level), textures.get(level)) else { break };
        for axis in 0..2 {
            let size = texture[axis].max(1) as f32;
            uv_scale[2 * slot + axis] = used[axis] as f32 / size;
            texel[2 * slot + axis] = 1.0 / size;
        }
    }
    (uv_scale, texel)
}

/// [`capture`], and on the first capture on a context (`checked` false) a check for GL errors.
fn capture_checked(
    gl: &glow::Context,
    programs: &Programs,
    chain: &mut [Target],
    fbo: Option<glow::Framebuffer>,
    region: PxRect,
    sizes: &[[i32; 2]],
    checked: &mut bool,
) -> Result<(), String> {
    let first = !*checked;
    if first {
        // Errors left by earlier drawing would be taken for the capture's.
        // SAFETY: only reads and clears the current context's error flags.
        for _ in 0..16 {
            if unsafe { gl.get_error() } == glow::NO_ERROR {
                break;
            }
        }
    }
    let result = capture(gl, programs, chain, fbo, region, sizes).and_then(|_| {
        // The first blit on a context is where an unsupported framebuffer shows.
        // SAFETY: only reads the current context's error flag.
        let error = if first { unsafe { gl.get_error() } } else { glow::NO_ERROR };
        if error == glow::NO_ERROR { Ok(()) } else { Err(format!("GL error {error:#x} while capturing the backdrop")) }
    });
    *checked = true;
    result
}

/// Copies `region` of `fbo` into level 0 of `chain` and blurs it down the chain, whose levels
/// are `sizes`. Returns whether a texture was reallocated.
fn capture(
    gl: &glow::Context,
    programs: &Programs,
    chain: &mut [Target],
    fbo: Option<glow::Framebuffer>,
    region: PxRect,
    sizes: &[[i32; 2]],
) -> Result<bool, String> {
    // SAFETY: egui_glow's context is current inside its paint callback.
    unsafe { gl.active_texture(glow::TEXTURE0) };
    // Before any binding below: reallocating rebinds the framebuffer and texture.
    let mut reallocated = false;
    for (target, size) in chain.iter_mut().zip(sizes) {
        reallocated |= target.ensure(gl, *size)?;
    }
    let (Some(first), Some(size0)) = (chain.first(), sizes.first()) else { return Ok(reallocated) };
    // SAFETY: the context is current and every object belongs to it. No level is sampled
    // while it's the one being drawn to.
    unsafe {
        gl.disable(glow::SCISSOR_TEST);
        gl.bind_framebuffer(glow::READ_FRAMEBUFFER, fbo);
        gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(first.fbo));
        let PxRect { x, y, w, h } = region;
        gl.blit_framebuffer(x, y, x + w, y + h, 0, 0, size0[0], size0[1], glow::COLOR_BUFFER_BIT, glow::LINEAR);

        let blur = &programs.blur;
        gl.disable(glow::BLEND);
        gl.use_program(Some(blur.program));
        gl.bind_vertex_array(Some(programs.vao));
        gl.uniform_1_i32(blur.src.as_ref(), 0);
        gl.uniform_4_f32_slice(blur.quad.as_ref(), &FULL_QUAD);
        for (pair, used) in chain.windows(2).zip(sizes.windows(2)) {
            let ([source, target], [source_used, target_used]) = (pair, used) else { continue };
            let [tw, th] = source.size.map(|v| v.max(1) as f32);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.fbo));
            gl.viewport(0, 0, target_used[0], target_used[1]);
            gl.bind_texture(glow::TEXTURE_2D, Some(source.texture));
            gl.uniform_2_f32(blur.texel.as_ref(), 1.0 / tw, 1.0 / th);
            gl.uniform_2_f32(blur.src_scale.as_ref(), source_used[0] as f32 / tw, source_used[1] as f32 / th);
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
        }
    }
    Ok(reallocated)
}

/// The glass element's outline, in points, and the framebuffer it's on.
struct Shape {
    rect: Rect,
    radius: f32,
    ppp: f32,
    screen: [u32; 2],
}

/// One glass to draw, from the chain it samples.
struct GlassDraw<'a> {
    info: &'a PaintCallbackInfo,
    fbo: Option<glow::Framebuffer>,
    shape: Shape,
    mat: &'a Material,
    region: PxRect,
    quality: Quality,
    sizes: &'a [[i32; 2]],
    /// The chain to sample: the scratch chain or a cache entry's.
    chain: &'a [Target],
}

fn draw_glass(gl: &glow::Context, programs: &Programs, draw: &GlassDraw<'_>) {
    let GlassDraw { info, fbo, shape: _, mat, region, quality, sizes, chain } = *draw;
    let Some(first) = chain.first() else { return };
    let Shape { rect, radius, ppp, screen } = draw.shape;
    let squircle = geometry::squircle([rect.width() * ppp, rect.height() * ppp], radius * ppp, mat.corner_smoothing);
    let center = rect.center();
    let screen_h = screen[1] as i32;
    let textures: Vec<[i32; 2]> = chain.iter().map(|t| t.size).collect();
    let (uv_scale, texel) = chain_uniforms(sizes, &textures);
    let viewport = info.viewport_in_pixels();
    let clip = info.clip_rect_in_pixels();
    let glass = &programs.glass;
    // SAFETY: the context is current and every object belongs to it. `fbo`, drawn to, is not
    // one of the sampled levels' framebuffers.
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        gl.viewport(viewport.left_px, viewport.from_bottom_px, viewport.width_px, viewport.height_px);
        gl.enable(glow::SCISSOR_TEST);
        gl.scissor(clip.left_px, clip.from_bottom_px, clip.width_px, clip.height_px);
        gl.enable(glow::BLEND);
        gl.blend_equation(glow::FUNC_ADD);
        gl.blend_func_separate(glow::ONE, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
        gl.use_program(Some(glass.program));
        gl.bind_vertex_array(Some(programs.vao));

        gl.uniform_4_f32_slice(glass.quad.as_ref(), &FULL_QUAD);
        gl.uniform_4_f32_slice(glass.params.as_ref(), mat.to_uniforms(ppp).as_flattened());
        gl.uniform_4_f32(glass.shape0.as_ref(), center.x * ppp, center.y * ppp, squircle.half[0], squircle.half[1]);
        gl.uniform_4_f32(glass.shape1.as_ref(), squircle.radii[0], squircle.radii[1], squircle.power, screen_h as f32);
        gl.uniform_4_f32(glass.region.as_ref(), region.x as f32, region.top(screen_h) as f32, region.w as f32, region.h as f32);
        gl.uniform_1_i32(glass.levels.as_ref(), chain.len() as i32);
        gl.uniform_2_f32_slice(glass.uv_scale.as_ref(), &uv_scale);
        gl.uniform_2_f32_slice(glass.texel_size.as_ref(), &texel);
        gl.uniform_1_f32(glass.level0_scale.as_ref(), quality.capture_scale());
        gl.uniform_1_f32(glass.mobile.as_ref(), if quality == Quality::Mobile { 1.0 } else { 0.0 });
        for ((unit, sampler), slot) in (0u32..).zip(&glass.samplers).zip(0usize..) {
            let level = chain.get(slot).unwrap_or(first);
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, Some(level.texture));
            gl.uniform_1_i32(sampler.as_ref(), unit as i32);
        }
        gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
    }
}

/// Puts back what egui_glow doesn't reset after a callback, and unbinds our objects.
fn restore(gl: &glow::Context, fbo: Option<glow::Framebuffer>, screen: [u32; 2]) {
    // SAFETY: the context is current inside the paint callback.
    unsafe {
        for unit in (0..MAX_LEVELS as u32).rev() {
            gl.active_texture(glow::TEXTURE0 + unit);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        gl.bind_framebuffer(glow::FRAMEBUFFER, fbo);
        gl.bind_vertex_array(None);
        gl.use_program(None);
        gl.viewport(0, 0, screen[0] as i32, screen[1] as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(x: i32, y: i32, w: i32, h: i32) -> PxRect {
        PxRect { x, y, w, h }
    }

    #[test]
    fn glsl_versions_are_read_from_driver_strings() {
        assert_eq!(glsl_version("4.60 NVIDIA"), Some((4, 60)));
        assert_eq!(glsl_version("1.50"), Some((1, 50)));
        assert_eq!(glsl_version("3.30 - Build 31.0"), Some((3, 30)));
        assert_eq!(glsl_version("OpenGL ES GLSL ES 3.00"), Some((3, 0)));
        assert_eq!(glsl_version("4.10"), Some((4, 10)));
        assert_eq!(glsl_version(""), None);
    }

    #[test]
    fn version_lines() {
        let line = |v, glsl| version_line(v, glsl);
        assert_eq!(line(ShaderVersion::Es300, "OpenGL ES GLSL ES 3.00"), Some("#version 300 es\n"));
        assert_eq!(line(ShaderVersion::Gl140, "1.40"), Some("#version 140\n"));
        assert_eq!(line(ShaderVersion::Gl140, "1.50"), Some("#version 150\n"));
        assert_eq!(line(ShaderVersion::Gl140, "3.30"), Some("#version 330 core\n"));
        assert_eq!(line(ShaderVersion::Gl140, "4.60 NVIDIA"), Some("#version 330 core\n"));
        assert_eq!(line(ShaderVersion::Es100, "OpenGL ES GLSL ES 1.00"), None);
        assert_eq!(line(ShaderVersion::Gl120, "1.20"), None);
    }

    fn slot(layer: &str, idx: usize) -> Option<Slot> {
        Some(Slot { layer: egui::LayerId::new(egui::Order::Middle, egui::Id::new(layer)), idx })
    }

    #[test]
    fn glass_painted_back_to_back_shares_one_capture() {
        let (a, b, c) = (px(0, 0, 100, 40), px(0, 50, 100, 40), px(0, 100, 100, 40));
        let runs = share_runs(&[(slot("l", 3), Some(a)), (slot("l", 4), Some(b)), (slot("l", 5), Some(c))], 16);
        let all = px(0, 0, 100, 140);
        assert_eq!(runs, vec![(0, Some(all)); 3]);
    }

    #[test]
    fn anything_painted_between_glass_splits_the_run() {
        let (a, b) = (px(0, 0, 100, 40), px(0, 50, 100, 40));
        // Something (a label) at index 4 of the layer.
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (slot("l", 5), Some(b))], 16), vec![(0, Some(a)), (1, Some(b))]);
        // Another layer.
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (slot("m", 4), Some(b))], 16), vec![(0, Some(a)), (1, Some(b))]);
        // Glass from `shape`, whose place isn't known.
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (None, Some(b))], 16), vec![(0, Some(a)), (1, Some(b))]);
    }

    #[test]
    fn far_apart_or_off_screen_glass_captures_alone() {
        let (a, far) = (px(0, 0, 100, 40), px(500, 0, 100, 40));
        assert_eq!(share_runs(&[(slot("l", 3), Some(a)), (slot("l", 4), Some(far))], 16), vec![(0, Some(a)), (1, Some(far))]);
        assert_eq!(share_runs(&[(slot("l", 3), None), (slot("l", 4), Some(a))], 16), vec![(0, None), (1, Some(a))]);
    }

    #[test]
    fn unused_chain_slots_repeat_level_0() {
        let used = [[100, 60], [50, 30], [25, 15], [13, 8]];
        let textures = [[200, 120], [100, 30], [25, 15], [16, 8]];
        let (uv_scale, texel) = chain_uniforms(&used, &textures);
        assert_eq!(uv_scale[..8], [0.5, 0.5, 0.5, 1.0, 1.0, 1.0, 0.8125, 1.0]);
        assert_eq!(texel[2..4], [0.01, 1.0 / 30.0]);
        for slot in [4, 5] {
            assert_eq!(uv_scale[2 * slot..2 * slot + 2], uv_scale[..2]);
            assert_eq!(texel[2 * slot..2 * slot + 2], texel[..2]);
        }
    }
}
