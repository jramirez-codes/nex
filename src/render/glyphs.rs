//! A per-character glyph cache over egui's font atlas, and the per-pane mesh built from it.
//!
//! Laying out text is the slow part of drawing a terminal with egui: whenever a row's text
//! changes, every run on it is shaped from scratch. A terminal doesn't need shaping — every
//! glyph sits in a known cell — so each character is laid out once to learn where its
//! bitmap lives in egui's font atlas, and from then on drawing it is one textured quad.
//! Backgrounds, glyphs and the straight parts of box drawing for a whole pane go into
//! [`Mesh`]es, which egui uploads as-is (no tessellation per frame). Box-drawing rects are
//! tessellated once, when the mesh is built, exactly as egui would tessellate them as shapes.
//!
//! A pane's meshes hold about a megabyte of vertices, so rebuilding them from scratch costs
//! an allocation spree. Instead the cache keeps the `Arc`s it handed to egui and, at the
//! start of the next frame, takes back the buffers egui has let go of as spares for the next
//! rebuild. One-frame meshes ([`GridMesh::scratch`]) stay out of this.

use std::collections::HashMap;
use std::sync::Arc;

use alacritty_terminal::term::cell::Flags;
use egui::epaint::{RectShape, Tessellator, WHITE_UV};
use egui::{Color32, Context, Mesh, Painter, Pos2, Rect, TextureId, Vec2};

use crate::render::{CellMetrics, font_for};

/// Where a glyph's bitmap is drawn relative to its cell, and where it sits in the atlas.
#[derive(Clone, Copy)]
struct Glyph {
    /// Top-left of the bitmap relative to the cell's top-left, before centering.
    offset: Vec2,
    size: Vec2,
    /// Texel rectangle in the font atlas.
    uv_min: [u16; 2],
    uv_max: [u16; 2],
    /// Laid-out width, used to center non-ASCII glyphs in their cells.
    advance: f32,
}

/// A looked-up glyph: `None` for characters with nothing to draw.
type Slot = Option<Glyph>;

/// The glyphs of one font size. ASCII (nearly every cell) is a plain table lookup; anything
/// else goes through a map.
struct SizeGlyphs {
    /// Indexed by style (bold = 1, italic = 2) then character; `None` = not looked up yet.
    ascii: [[Option<Slot>; 128]; 4],
    other: HashMap<(char, usize), Slot>,
}

impl SizeGlyphs {
    fn new() -> Box<Self> {
        Box::new(Self { ascii: [[None; 128]; 4], other: HashMap::new() })
    }
}

fn style_index(style: Flags) -> usize {
    usize::from(style.contains(Flags::BOLD)) | usize::from(style.contains(Flags::ITALIC)) << 1
}

#[derive(Default)]
pub struct GlyphCache {
    /// Keyed by font size bits (panes can be zoomed to different sizes).
    sizes: HashMap<u32, Box<SizeGlyphs>>,
    ppp: f32,
    /// Atlas fill ratio last seen. egui throws the atlas away when it gets full (or the
    /// texture limits change), and a drop in the fill ratio is how that shows up here.
    atlas_fill: f32,
    /// Atlas size the current frame's meshes were built against.
    atlas_size: [usize; 2],
    /// Bumped whenever cached glyphs are thrown away.
    epoch: u64,
    /// Emptied meshes whose buffers are kept for the next rebuild.
    spare: Vec<Mesh>,
    /// Meshes handed to egui (we hold a clone of each `Arc`), taken back as spares once egui
    /// and the terminal's frame cache have dropped theirs.
    live: Vec<Arc<Mesh>>,
}

/// Most spare meshes kept (a few panes' worth of three meshes each).
const MAX_SPARE: usize = 8;
/// Most handed-out meshes tracked; past this the oldest are simply not recycled, so closed
/// panes can't make the list grow forever.
const MAX_LIVE: usize = 64;

impl GlyphCache {
    /// Call once per frame before painting terminals.
    pub fn begin_frame(&mut self, ctx: &Context) {
        self.reclaim();
        let ppp = ctx.pixels_per_point();
        let (fill, size) = ctx.fonts(|f| (f.font_atlas_fill_ratio(), f.font_image_size()));
        if ppp != self.ppp || fill < self.atlas_fill {
            self.sizes.clear();
            self.epoch += 1;
        }
        self.ppp = ppp;
        self.atlas_fill = fill;
        self.atlas_size = size;
    }

    /// Take back the meshes nobody else holds any more as spares, and trim both lists.
    fn reclaim(&mut self) {
        let Self { spare, live, .. } = self;
        live.retain_mut(|arc| {
            // Only ours left (egui and the frame cache dropped theirs): take the buffers back.
            let Some(mesh) = Arc::get_mut(arc) else { return true };
            let mut mesh = std::mem::take(mesh);
            mesh.vertices.clear();
            mesh.indices.clear();
            spare.push(mesh);
            false
        });
        if spare.len() > MAX_SPARE {
            // Keep the biggest buffers.
            spare.sort_unstable_by_key(|m| std::cmp::Reverse(m.vertices.capacity()));
            spare.truncate(MAX_SPARE);
        }
        if live.len() > MAX_LIVE {
            live.drain(..live.len() - MAX_LIVE);
        }
    }

    /// Identifies the atlas layout that texture coordinates built now refer to. Meshes built
    /// under a different value must be rebuilt.
    pub fn epoch(&self) -> (u64, [usize; 2]) {
        (self.epoch, self.atlas_size)
    }

    /// Call once per frame after painting. If laying out new text grew the atlas after some
    /// meshes were built, their texture coordinates are off for this frame: draw another.
    pub fn end_frame(&mut self, ctx: &Context) {
        if ctx.fonts(|f| f.font_image_size()) != self.atlas_size {
            ctx.request_repaint();
        }
    }
}

/// Lay out `c` alone to find its bitmap in the atlas (rasterizing it there if needed).
fn look_up(painter: &Painter, c: char, style: Flags, font_size: f32) -> Slot {
    // Encoded on the stack; egui's layout wants an owned `String`, so that is the one copy.
    let text = String::from(&*c.encode_utf8(&mut [0; 4]));
    let galley = painter.layout_no_wrap(text, font_for(style, font_size), Color32::WHITE);
    let row = galley.rows.first()?;
    let g = row.glyphs.first()?;
    (!g.uv_rect.is_nothing()).then(|| Glyph {
        offset: row.pos.to_vec2() + g.pos.to_vec2() + g.uv_rect.offset,
        size: g.uv_rect.size,
        uv_min: g.uv_rect.min,
        uv_max: g.uv_rect.max,
        advance: galley.size().x,
    })
}

/// The quads for one pane: cell backgrounds first, then glyphs on top, then the box-drawing
/// rects.
pub struct GridMesh<'a> {
    glyphs_of_size: &'a mut SizeGlyphs,
    atlas_fill: &'a mut f32,
    painter: &'a Painter,
    ppp: f32,
    /// 1 / atlas size, to turn texel coordinates into UVs.
    uv_scale: Vec2,
    backgrounds: Mesh,
    glyphs: Mesh,
    /// Box-drawing and block rects, tessellated as egui would tessellate `Shape::Rect`s.
    boxes: Mesh,
    /// Made on the first box-drawing rect.
    tess: Option<Tessellator>,
    /// Where `into_shapes` records the meshes it hands to egui; `None` for one-frame meshes,
    /// which don't take part in recycling.
    live: Option<&'a mut Vec<Arc<Mesh>>>,
}

impl<'a> GridMesh<'a> {
    /// A mesh for one pane at `font_size`, with room for about `cells` glyphs.
    pub fn new(cache: &'a mut GlyphCache, painter: &'a Painter, font_size: f32, cells: usize) -> Self {
        Self::build(cache, painter, font_size, cells, true)
    }

    /// A small mesh drawn for one frame only (the cursor's cell): it never takes or gives
    /// buffers to the cache's spares.
    #[allow(dead_code)] // Used by the cursor overlay (part 2), which removes this line.
    pub fn scratch(cache: &'a mut GlyphCache, painter: &'a Painter, font_size: f32) -> Self {
        Self::build(cache, painter, font_size, 2, false)
    }

    fn build(cache: &'a mut GlyphCache, painter: &'a Painter, font_size: f32, cells: usize, recycle: bool) -> Self {
        let GlyphCache { sizes, ppp, atlas_fill, atlas_size, spare, live, .. } = cache;
        let mut take = |quads: usize, biggest: bool| {
            let taken = if !recycle {
                None
            } else if biggest {
                let best = (0..spare.len()).max_by_key(|&i| spare[i].vertices.capacity());
                best.map(|i| spare.swap_remove(i))
            } else {
                spare.pop()
            };
            let mut m = taken.unwrap_or_else(|| Mesh::with_texture(TextureId::default()));
            m.texture_id = TextureId::default();
            m.vertices.reserve(quads * 4);
            m.indices.reserve(quads * 6);
            m
        };
        let glyphs = take(cells, true);
        let backgrounds = take(64, false);
        let boxes = take(0, false);
        Self {
            glyphs_of_size: sizes.entry(font_size.to_bits()).or_insert_with(SizeGlyphs::new),
            atlas_fill,
            painter,
            ppp: *ppp,
            uv_scale: Vec2::new(1.0 / atlas_size[0] as f32, 1.0 / atlas_size[1] as f32),
            backgrounds,
            glyphs,
            boxes,
            tess: None,
            live: recycle.then_some(live),
        }
    }

    pub fn background(&mut self, rect: Rect, color: Color32) {
        self.backgrounds.add_rect_with_uv(rect, Rect::from_min_max(WHITE_UV, WHITE_UV), color);
    }

    /// A filled box-drawing rect, in the same triangles egui would make of
    /// `Shape::rect_filled(rect, 0.0, color)` (anti-aliased edges included).
    pub fn box_rect(&mut self, rect: Rect, color: Color32) {
        let painter = self.painter;
        let tess = self.tess.get_or_insert_with(|| {
            let ctx = painter.ctx();
            let options = ctx.tessellation_options(|o| *o);
            let font_tex_size = ctx.fonts(|f| f.font_image_size());
            Tessellator::new(ctx.pixels_per_point(), options, font_tex_size, Vec::new())
        });
        tess.tessellate_rect(&RectShape::filled(rect, 0.0, color), &mut self.boxes);
    }

    fn glyph_for(&mut self, c: char, style: Flags, font_size: f32) -> Slot {
        let s = style_index(style);
        let table = &mut *self.glyphs_of_size;
        let cached = if c.is_ascii() { table.ascii[s][c as usize] } else { table.other.get(&(c, s)).copied() };
        if let Some(glyph) = cached {
            return glyph;
        }
        let glyph = look_up(self.painter, c, style, font_size);
        if c.is_ascii() {
            table.ascii[s][c as usize] = Some(glyph);
        } else {
            table.other.insert((c, s), glyph);
        }
        // Count this glyph's own atlas space, so it isn't mistaken for a reset next frame.
        *self.atlas_fill = self.painter.ctx().fonts(|f| f.font_atlas_fill_ratio());
        glyph
    }

    /// Draw `c` in the cell `cell` (one or two columns wide), if it has a bitmap.
    pub fn glyph(&mut self, cell: Rect, m: CellMetrics, c: char, style: Flags, fg: Color32) {
        let Some(g) = self.glyph_for(c, style, m.font_size) else { return };
        // ASCII sits at the cell's left edge like the font intends; other glyphs (symbols,
        // CJK, icons) are centered in their cells, but never shifted by more than half a cell.
        let shift = if c.is_ascii() { 0.0 } else { ((cell.width() - g.advance) / 2.0).clamp(0.0, m.width * 0.5) };
        let ppp = self.ppp;
        let snap = |v: f32| (v * ppp).round() / ppp;
        let min = cell.min + Vec2::new(shift, m.baseline_offset) + g.offset;
        let min = Pos2::new(snap(min.x), snap(min.y));
        let texel = |[x, y]: [u16; 2]| Pos2::new(x as f32 * self.uv_scale.x, y as f32 * self.uv_scale.y);
        let uv = Rect::from_min_max(texel(g.uv_min), texel(g.uv_max));
        self.glyphs.add_rect_with_uv(Rect::from_min_size(min, g.size), uv, fg);
    }

    /// The three meshes as shapes, in paint order: backgrounds, glyphs, box drawing.
    /// Background alpha follows window opacity.
    pub fn into_shapes(self, bg_alpha: f32) -> [egui::Shape; 3] {
        let Self { mut backgrounds, glyphs, boxes, mut live, .. } = self;
        let alpha = bg_alpha.max(0.85);
        for v in &mut backgrounds.vertices {
            v.color = v.color.gamma_multiply(alpha);
        }
        let mut shape = |mesh: Mesh| {
            let mesh = Arc::new(mesh);
            if let Some(live) = live.as_deref_mut() {
                live.push(Arc::clone(&mesh));
            }
            egui::Shape::Mesh(mesh)
        };
        [shape(backgrounds), shape(glyphs), shape(boxes)]
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use egui::epaint::{ClippedShape, Primitive};
    use egui::{LayerId, Shape};

    use super::*;

    fn ctx() -> Context {
        let ctx = Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        let _ = ctx.run(Default::default(), |_| {});
        ctx
    }

    const METRICS: CellMetrics = CellMetrics { width: 8.0, height: 17.0, baseline_offset: 0.0, font_size: 14.0, ppp: 1.0 };

    /// One frame, started like the app does, with `f` building meshes.
    fn pass<T>(ctx: &Context, cache: &mut GlyphCache, f: impl FnOnce(&mut GlyphCache, &Painter) -> T) -> T {
        let mut out = None;
        let mut f = Some(f);
        let _ = ctx.run(Default::default(), |ctx| {
            cache.begin_frame(ctx);
            let painter = ctx.layer_painter(LayerId::background());
            out = Some((f.take().unwrap())(cache, &painter));
        });
        out.unwrap()
    }

    /// A recycling mesh of `n` 'a' glyphs, as shapes.
    fn build(cache: &mut GlyphCache, painter: &Painter, n: usize) -> [Shape; 3] {
        let mut mesh = GridMesh::new(cache, painter, METRICS.font_size, n);
        for i in 0..n {
            let cell = Rect::from_min_size(Pos2::new((i % 240) as f32 * 8.0, (i / 240) as f32 * 17.0), Vec2::new(8.0, 17.0));
            mesh.glyph(cell, METRICS, 'a', Flags::empty(), Color32::WHITE);
        }
        mesh.into_shapes(1.0)
    }

    fn mesh_of(shape: &Shape) -> &Arc<Mesh> {
        match shape {
            Shape::Mesh(m) => m,
            _ => panic!("not a mesh"),
        }
    }

    #[test]
    fn a_rebuild_reuses_the_buffers_egui_let_go_of() {
        let ctx = ctx();
        let mut cache = GlyphCache::default();
        let first = pass(&ctx, &mut cache, |c, p| {
            let shapes = build(c, p, 2000);
            mesh_of(&shapes[1]).vertices.as_ptr()
        });
        let second = pass(&ctx, &mut cache, |c, p| {
            let shapes = build(c, p, 2000);
            assert_eq!(mesh_of(&shapes[1]).vertices.len(), 8000);
            mesh_of(&shapes[1]).vertices.as_ptr()
        });
        assert_eq!(first, second);
    }

    #[test]
    fn buffers_still_held_are_not_reused() {
        let ctx = ctx();
        let mut cache = GlyphCache::default();
        let (kept, first) = pass(&ctx, &mut cache, |c, p| {
            let shapes = build(c, p, 2000);
            let ptr = mesh_of(&shapes[1]).vertices.as_ptr();
            (shapes, ptr)
        });
        let second = pass(&ctx, &mut cache, |c, p| {
            let shapes = build(c, p, 2000);
            mesh_of(&shapes[1]).vertices.as_ptr()
        });
        assert_ne!(first, second);
        assert_eq!(mesh_of(&kept[1]).vertices.len(), 8000);
        assert_eq!(mesh_of(&kept[1]).vertices.as_ptr(), first);
    }

    #[test]
    fn scratch_meshes_never_touch_the_spares() {
        let ctx = ctx();
        let mut cache = GlyphCache::default();
        pass(&ctx, &mut cache, |c, p| drop(build(c, p, 100)));
        // Take the recycled buffers back, then see that scratch meshes leave the count alone.
        pass(&ctx, &mut cache, |_, _| ());
        let count = cache.spare.len();
        assert_eq!(count, 3);
        let shapes = pass(&ctx, &mut cache, |c, p| {
            let mut mesh = GridMesh::scratch(c, p, METRICS.font_size);
            mesh.glyph(Rect::from_min_size(Pos2::ZERO, Vec2::new(8.0, 17.0)), METRICS, 'a', Flags::empty(), Color32::WHITE);
            let shapes = mesh.into_shapes(1.0);
            assert_eq!(c.spare.len(), count);
            assert!(c.live.is_empty());
            shapes
        });
        drop(shapes);
        pass(&ctx, &mut cache, |_, _| ());
        assert_eq!(cache.spare.len(), count);
        assert!(cache.live.is_empty());
    }

    #[test]
    fn the_spares_stay_bounded() {
        let ctx = ctx();
        let mut cache = GlyphCache::default();
        let mut held = Vec::new();
        for i in 0..20 {
            let shapes = pass(&ctx, &mut cache, |c, p| build(c, p, 10 + i));
            assert!(cache.spare.len() <= MAX_SPARE);
            assert!(cache.live.len() <= MAX_LIVE);
            // Drop most of them, keeping some alive so `live` has something to trim.
            if i % 3 == 0 {
                held.push(shapes);
            }
        }
        // A burst of more meshes than the cap, all still held.
        for i in 0..30 {
            held.push(pass(&ctx, &mut cache, |c, p| build(c, p, 5 + i)));
            assert!(cache.live.len() <= MAX_LIVE + 3);
        }
        pass(&ctx, &mut cache, |_, _| ());
        assert!(cache.spare.len() <= MAX_SPARE);
        assert!(cache.live.len() <= MAX_LIVE);
        drop(held);
        pass(&ctx, &mut cache, |_, _| ());
        assert!(cache.spare.len() <= MAX_SPARE);
        assert!(cache.live.len() <= MAX_LIVE);
    }

    #[test]
    fn box_rects_are_tessellated_as_egui_would() {
        let rects = [
            Rect::from_min_size(Pos2::new(16.0, 8.0), Vec2::new(8.0, 1.0)),
            Rect::from_min_max(Pos2::new(3.3, 4.7), Pos2::new(11.9, 6.2)),
            Rect::from_min_size(Pos2::new(5.0, 0.0), Vec2::new(0.5, 17.0)),
            Rect::from_min_size(Pos2::new(8.0, 0.0), Vec2::new(2.0, 17.0)),
        ];
        let colors = [Color32::WHITE, Color32::from_rgba_unmultiplied(10, 200, 30, 64)];
        for ppp in [1.0, 1.5] {
            let ctx = ctx();
            ctx.set_pixels_per_point(ppp);
            let mut cache = GlyphCache::default();
            pass(&ctx, &mut cache, |c, p| {
                assert_eq!(p.ctx().pixels_per_point(), ppp);
                for r in rects {
                    for color in colors {
                        let mut mesh = GridMesh::new(c, p, METRICS.font_size, 1);
                        mesh.box_rect(r, color);
                        let ours = mesh.boxes.clone();

                        let ctx = p.ctx();
                        let mut tess = Tessellator::new(ppp, ctx.tessellation_options(|o| *o), ctx.fonts(|f| f.font_image_size()), Vec::new());
                        let prims =
                            tess.tessellate_shapes(vec![ClippedShape { clip_rect: Rect::EVERYTHING, shape: Shape::rect_filled(r, 0.0, color) }]);
                        assert_eq!(prims.len(), 1);
                        let Primitive::Mesh(theirs) = &prims[0].primitive else { panic!("not a mesh") };
                        assert_eq!(ours.vertices, theirs.vertices, "{r:?} {color:?} at {ppp}");
                        assert_eq!(ours.indices, theirs.indices, "{r:?} {color:?} at {ppp}");
                    }
                }
            });
        }
    }

    /// Run with `cargo test --release --lib render::glyphs::tests::measure_rebuild -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures time; run by hand"]
    fn measure_rebuild() {
        const REBUILDS: usize = 200;
        let ctx = ctx();
        let cells = 240 * 70;
        let mut cache = GlyphCache::default();
        pass(&ctx, &mut cache, |c, p| {
            // Warm the glyph table, so only the buffers differ between the runs.
            drop(build(c, p, 1));
        });
        let _ = ctx.run(Default::default(), |ctx| {
            let painter = ctx.layer_painter(LayerId::background());
            let start = Instant::now();
            for _ in 0..REBUILDS {
                cache.begin_frame(ctx);
                drop(build(&mut cache, &painter, cells));
            }
            let reuse = start.elapsed();

            let mut cache = GlyphCache::default();
            let mut kept = Vec::new();
            let start = Instant::now();
            for _ in 0..REBUILDS {
                cache.begin_frame(ctx);
                kept.push(build(&mut cache, &painter, cells));
            }
            let fresh = start.elapsed();
            drop(kept);

            eprintln!("reuse:    {reuse:?} total, {:?} per rebuild", reuse / REBUILDS as u32);
            eprintln!("no reuse: {fresh:?} total, {:?} per rebuild", fresh / REBUILDS as u32);
        });
    }
}
