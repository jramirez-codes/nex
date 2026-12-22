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
//! where in its layer each goes, while the UI is built, and [`runs::share_runs`] groups them. Glass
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
//! Files (start with [`Renderer::paint`]):
//! - `mod.rs`: the renderer: its state, the paint flow, context loss.
//! - `cache.rs`: the cross-frame capture cache.
//! - `runs.rs`: which `Mobile` glass shares one capture.
//! - `capture.rs`: copying the backdrop and blurring it down the chain.
//! - `draw.rs`: the glass pass and putting GL state back.
//! - `program.rs`: the two shader programs.
//! - `glsl.rs`: the shader sources and their `#version` line.
//! - `targets.rs`: the chain's textures and framebuffers.
//! - `shaders/`: the GLSL.

mod cache;
mod capture;
mod draw;
mod glsl;
mod program;
mod runs;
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
use capture::capture_checked;
use draw::{GlassDraw, MAX_LEVELS, Shape, draw_glass, restore};
use glsl::version_line;
use program::Programs;
use runs::{MERGE_GAP, share_runs};
use targets::{Target, delete_chain};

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
        let programs = Programs::new(gl, version)?;
        let levels = (quality.blur_levels() as usize + 1).min(MAX_LEVELS);
        let chain = (0..levels).map(|_| Target::new(gl)).collect::<Result<_, _>>()?;
        Ok(Self { programs, chain })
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
    /// The pass [`runs::share_runs`] last ran for, and its result.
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
    /// A renderer for `gl`; `None` where glass can't draw (see [`glsl::version_line`]) or the window's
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
        if !self.ready(painter) {
            return;
        }
        let ppp = info.pixels_per_point;
        let screen = info.screen_size_px;
        let Some(region) = geometry::capture_region(rect, mat, ppp, screen) else { return };
        // The capture this glass reads, and the key under which glass after it may reuse it.
        let (region, key) = match self.quality {
            Quality::Mobile => planned.and_then(|(pass, planned)| self.shared_region(pass, planned, rect, ppp, screen)).unwrap_or((region, None)),
            Quality::Desktop => (region, None),
        };
        let frame = self.evict_unused();
        // Taken out so `pick_source` can borrow them next to `self`; put back below.
        let Some(mut objects) = self.objects.take() else { return };
        let gl_arc = self.gl.clone();
        let gl = &*gl_arc;
        let quality = self.quality;
        let fbo = painter.intermediate_fbo();
        let sizes = level_sizes(quality, region, objects.chain.len());
        let job = CaptureJob { fbo, region, screen, ppp, sizes: &sizes, serial, run: key, frame };
        match self.pick_source(&mut objects, &job) {
            Ok(source) => {
                let chain: &[Target] = match source {
                    Source::Cache(i) => &self.cache.entries[i].chain,
                    Source::Scratch => &objects.chain,
                };
                let shape = Shape { rect, radius, ppp, screen };
                draw_glass(gl, &objects.programs, &GlassDraw { info, fbo, shape, mat, region, quality, sizes: &sizes, chain });
            }
            Err(err) => {
                // Glass that can't capture would draw nothing every frame: give the fallback.
                self.fail(&err);
            }
        }
        restore(gl, fbo, screen);
        self.objects = Some(objects);
    }

    /// Whether glass can draw now: moves to the painter's context if the old one was lost and
    /// builds the GL objects on the first paint. False once broken.
    fn ready(&mut self, painter: &egui_glow::Painter) -> bool {
        if self.broken {
            return false;
        }
        if !Arc::ptr_eq(painter.gl(), &self.gl) {
            self.rebuild(painter.gl());
            if self.broken {
                return false;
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
                    return false;
                }
            }
        }
        true
    }

    /// The tracker's frame; on a new frame, frees the chains of cache entries no longer used.
    fn evict_unused(&mut self) -> u64 {
        let frame = self.tracker.lock().map_or(self.evicted, |t| t.frame());
        if frame != self.evicted {
            self.evicted = frame;
            for chain in self.cache.evict(frame) {
                delete_chain(&self.gl, chain);
            }
        }
        frame
    }

    /// Where the chain this glass draws from comes from, capturing if nothing can be reused.
    fn pick_source(&mut self, objects: &mut Objects, job: &CaptureJob<'_>) -> Result<Source, String> {
        let CaptureJob { fbo, region, screen, ppp, sizes, serial, run: key, frame } = *job;
        let Objects { programs, chain: scratch } = objects;
        let gl_arc = self.gl.clone();
        let gl = &*gl_arc;
        if let Some(run) = key {
            // A glass of the run already drew from a capture this frame.
            if let Some(i) = self.cache.run_entry(run, frame) {
                self.stats.reuses += 1;
                note_painted(&self.tracker, serial, self.cache.entries[i].version);
                return Ok(Source::Cache(i));
            }
            if self.last_capture == key {
                self.stats.reuses += 1;
                note_painted(&self.tracker, serial, self.scratch_version);
                return Ok(Source::Scratch);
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
                    return Ok(Source::Cache(i));
                }
                Lookup::Stale(i) => {
                    let result = capture_checked(gl, programs, &mut self.cache.entries[i].chain, fbo, region, sizes, &mut self.checked);
                    if let Err(err) = result {
                        delete_chain(gl, self.cache.entries.remove(i).chain);
                        return Err(err);
                    }
                    let version = self.cache.next_version();
                    let entry = &mut self.cache.entries[i];
                    (entry.snapshot, entry.version, entry.used, entry.run) = (snapshot, version, frame, key);
                    self.stats.captures += 1;
                    note_painted(&self.tracker, serial, version);
                    return Ok(Source::Cache(i));
                }
                Lookup::Miss => {
                    let mut chain = (0..scratch.len()).map(|_| Target::new(gl)).collect::<Result<Vec<_>, _>>()?;
                    if let Err(err) = capture_checked(gl, programs, &mut chain, fbo, region, sizes, &mut self.checked) {
                        delete_chain(gl, chain);
                        return Err(err);
                    }
                    let version = self.cache.next_version();
                    self.cache.entries.push(Entry { key: ckey, snapshot, chain, version, used: frame, run: key });
                    self.stats.captures += 1;
                    note_painted(&self.tracker, serial, version);
                    return Ok(Source::Cache(self.cache.entries.len() - 1));
                }
                Lookup::Scratch => {}
            }
        }
        capture_checked(gl, programs, scratch, fbo, region, sizes, &mut self.checked)?;
        self.last_capture = key;
        self.scratch_version = self.cache.next_version();
        self.stats.captures += 1;
        note_painted(&self.tracker, serial, self.scratch_version);
        Ok(Source::Scratch)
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

    /// The region of the run (see [`runs::share_runs`]) that planned glass `planned` of `pass` is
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

/// One capture a glass needs: what to copy, and for whom.
struct CaptureJob<'a> {
    fbo: Option<glow::Framebuffer>,
    region: PxRect,
    screen: [u32; 2],
    ppp: f32,
    /// The chain's level sizes for `region`.
    sizes: &'a [[i32; 2]],
    /// The glass's serial (see `restyle::Call::serial`).
    serial: u64,
    /// The Mobile run it is in (pass, first glass): set for every planned Mobile glass still
    /// where it was planned, a run of one included. `None` on Desktop, and for glass that
    /// captures alone (restyled, or moved since it was planned).
    run: Option<(u64, usize)>,
    frame: u64,
}

/// The size of each of `levels` chain levels for a capture of `region`: Mobile captures at half size.
fn level_sizes(quality: Quality, region: PxRect, levels: usize) -> Vec<[i32; 2]> {
    let size0 = match quality {
        Quality::Mobile => geometry::level_size([region.w, region.h], 1),
        Quality::Desktop => [region.w, region.h],
    };
    (0..levels).map(|level| if level == 0 { size0 } else { geometry::level_size(size0, level as u32) }).collect()
}

/// Tells the tracker glass `serial` drew from the capture `version`. A poisoned lock skips it.
fn note_painted(tracker: &Mutex<Tracker>, serial: u64, version: u64) {
    if let Ok(mut t) = tracker.lock() {
        t.painted(serial, version);
    }
}
