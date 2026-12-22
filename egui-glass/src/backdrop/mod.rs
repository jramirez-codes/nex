//! What each glass's backdrop held, frame to frame, so the renderer can keep a blurred
//! capture while nothing behind the glass has changed.
//!
//! A glass callback captures the framebuffer where it reads. Those pixels are exactly what the
//! shapes painted before it there drew: egui paints the frame's shapes in order over the
//! clear color. So [`Plugin`] keeps the shapes of each frame's output ([`Tracker::set_output`],
//! from egui's output hook, after layers are ordered and transformed), and at paint time
//! [`Tracker::snapshot`] lists the ones before a glass that touch the area it reads. Two
//! equal snapshots mean the same pixels, so the renderer reuses the capture it blurred then.
//!
//! What a snapshot can't see, it refuses to vouch for: a paint callback that isn't glass or a
//! shape drawn with a user (native) texture makes the snapshot `None`, and the glass captures
//! as it always did. Anything that changes pixels without changing shapes bumps the epoch every
//! snapshot carries: texture updates in the output, a new pixels-per-point or tessellation
//! options, and [`crate::invalidate`] for what only the host knows (its clear color).
//!
//! Only painted frames count ([`Tracker::frame`]): a pass egui discards and repeats paints no
//! glass. Turning glass back on after outputs went unread invalidates, since their texture
//! updates were never seen.
//!
//! Glass painted earlier in the area counts by the version of the capture it drew from
//! ([`Tracker::painted`]), so a change behind it reaches the glass in front too.
//!
//! This assumes the shapes egui hands out are the ones painted: nothing may change
//! `FullOutput::shapes` after the output hook (eframe doesn't).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::epaint::{ClippedShape, TessellationOptions};
use egui::{Context, FullOutput, Rect, Shape, TextureId};

use crate::Material;
use crate::restyle;

/// One shape of the latest output, flattened, with what it can touch.
#[derive(Clone, Debug)]
struct Item {
    /// What it can touch: its bounds (grown for antialiasing) within its clip.
    area: Rect,
    kind: Kind,
}

#[derive(Clone, Debug)]
enum Kind {
    Shape {
        clip: Rect,
        shape: Shape,
    },
    Glass {
        serial: u64,
        clip: Rect,
        rect: Rect,
        radius: f32,
        mat: Material,
    },
    /// Pixels nobody can vouch for: a paint callback that isn't glass, or a user texture.
    Opaque,
}

/// One thing painted before a glass, as a snapshot keeps it.
#[derive(Clone, Debug)]
enum SnapItem {
    Shape {
        clip: Rect,
        shape: Shape,
    },
    /// No serial: serials differ every frame.
    Glass {
        clip: Rect,
        rect: Rect,
        radius: f32,
        mat: Material,
        version: u64,
    },
}

impl SnapItem {
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Glass { clip: c1, rect: r1, radius: d1, mat: m1, version: v1 },
                Self::Glass { clip: c2, rect: r2, radius: d2, mat: m2, version: v2 },
            ) => c1 == c2 && r1 == r2 && d1 == d2 && m1 == m2 && v1 == v2,
            (Self::Shape { clip: c1, shape: s1 }, Self::Shape { clip: c2, shape: s2 }) => c1 == c2 && same_shape(s1, s2),
            _ => false,
        }
    }
}

/// Whether two shapes draw the same pixels. Text and meshes compare by pointer first: egui
/// hands back the same allocation for what didn't change.
fn same_shape(a: &Shape, b: &Shape) -> bool {
    match (a, b) {
        (Shape::Text(a), Shape::Text(b)) => {
            (Arc::ptr_eq(&a.galley, &b.galley) || a.galley == b.galley)
                && a.pos == b.pos
                && a.underline == b.underline
                && a.fallback_color == b.fallback_color
                && a.override_text_color == b.override_text_color
                && a.opacity_factor == b.opacity_factor
                && a.angle == b.angle
        }
        (Shape::Mesh(a), Shape::Mesh(b)) => Arc::ptr_eq(a, b) || a == b,
        _ => a == b,
    }
}

/// What was painted before one glass where it reads, as of one frame. Compare two with `==`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Snapshot {
    epoch: u64,
    items: Vec<SnapItem>,
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.epoch == other.epoch && self.items.len() == other.items.len() && self.items.iter().zip(&other.items).all(|(a, b)| a.same(b))
    }
}

/// The latest frame's shapes and the glass among them, shared by the [`Plugin`] that fills it
/// and the renderer that reads it.
#[derive(Debug, Default)]
pub(crate) struct Tracker {
    epoch: u64,
    frame: u64,
    /// Whether glass painted since the last output.
    drawn: bool,
    last_pass: Option<(f32, TessellationOptions)>,
    /// The latest output's shapes in paint order, up to its last glass.
    items: Vec<Item>,
    /// Glass serial → its index in `items`.
    glass: HashMap<u64, usize>,
    /// Glass serial → the version it drew from this frame.
    painted: HashMap<u64, u64>,
}

/// Adds the leaves of `shape` (clipped to `clip`) to `items` and `glass`.
fn flatten(shape: &Shape, clip: Rect, items: &mut Vec<Item>, glass: &mut HashMap<u64, usize>) {
    match shape {
        Shape::Noop => {}
        Shape::Vec(shapes) => {
            for shape in shapes {
                flatten(shape, clip, items, glass);
            }
        }
        Shape::Callback(cb) => {
            let area = cb.rect.intersect(clip);
            if let Some((call, _)) = restyle::find(cb) {
                let (rect, radius) = call.follow(cb.rect);
                glass.insert(call.serial, items.len());
                items.push(Item { area, kind: Kind::Glass { serial: call.serial, clip, rect, radius, mat: call.mat } });
            } else {
                items.push(Item { area, kind: Kind::Opaque });
            }
        }
        _ => {
            let area = reach(shape).intersect(clip);
            let kind = if matches!(shape.texture_id(), TextureId::User(_)) { Kind::Opaque } else { Kind::Shape { clip, shape: shape.clone() } };
            items.push(Item { area, kind });
        }
    }
}

/// What `shape` can touch: its bounds grown by 1 point for antialiasing, and for text the
/// underline epaint draws along the bottom of each row.
fn reach(shape: &Shape) -> Rect {
    let Shape::Text(t) = shape else {
        return shape.visual_bounding_rect().expand(1.0);
    };
    let mut rect = shape.visual_bounding_rect();
    for row in &t.galley.rows {
        if !row.visuals.mesh.is_empty() {
            rect = rect.union(row.visuals.mesh_bounds.translate(row.pos.to_vec2() + t.pos.to_vec2()));
        }
    }
    if t.angle != 0.0 {
        let reach =
            [rect.left_top(), rect.right_top(), rect.left_bottom(), rect.right_bottom()].iter().map(|c| (*c - t.pos).length()).fold(0.0, f32::max);
        rect = Rect::from_center_size(t.pos, egui::Vec2::splat(2.0 * reach));
    }
    rect.expand(t.underline.width + 1.0)
}

/// Whether `shape` holds a callback that is glass.
fn has_glass(shape: &Shape) -> bool {
    match shape {
        Shape::Callback(cb) => restyle::find(cb).is_some(),
        Shape::Vec(shapes) => shapes.iter().any(has_glass),
        _ => false,
    }
}

impl Tracker {
    /// Called as each pass ends: a change of `ppp` or `tess` since the last call bumps the
    /// epoch (the same shapes then draw other pixels).
    pub(crate) fn note_pass(&mut self, ppp: f32, tess: &TessellationOptions) {
        if let Some((last_ppp, last_tess)) = &self.last_pass
            && (*last_ppp != ppp || last_tess != tess)
        {
            self.epoch += 1;
        }
        self.last_pass = Some((ppp, *tess));
    }

    /// Replaces the frame with the output's `shapes` (paint order). The frame count advances
    /// only if glass painted ([`Tracker::painted`]) since the previous output: a pass egui
    /// discards and repeats paints nothing and isn't a frame.
    /// `textures_changed` (the output updates or frees a texture) bumps the epoch.
    pub(crate) fn set_output(&mut self, shapes: &[ClippedShape], textures_changed: bool) {
        if std::mem::take(&mut self.drawn) {
            self.frame += 1;
        }
        self.painted.clear();
        if textures_changed {
            self.epoch += 1;
        }
        self.items.clear();
        self.glass.clear();
        // Most outputs have no glass: look before cloning anything.
        if !shapes.iter().any(|s| has_glass(&s.shape)) {
            return;
        }
        for ClippedShape { clip_rect, shape } in shapes {
            flatten(shape, *clip_rect, &mut self.items, &mut self.glass);
        }
        // What is painted after the last glass is never read.
        let keep = self.glass.values().max().map_or(0, |&last| last + 1);
        self.items.truncate(keep);
    }

    /// Makes every snapshot taken before unequal to every one taken after.
    pub(crate) fn invalidate(&mut self) {
        self.epoch += 1;
    }

    /// How many painted frames: an output advances it only if glass painted since the one before.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// What was painted before glass `serial` (its [`crate::restyle`] call's serial) in the
    /// latest frame, where it touches `area` (points). `None` when that glass isn't in the
    /// latest frame, or something there can't be compared.
    pub(crate) fn snapshot(&self, serial: u64, area: Rect) -> Option<Snapshot> {
        let &end = self.glass.get(&serial)?;
        let mut items = Vec::new();
        for item in &self.items[..end] {
            if item.area.is_negative() || !item.area.intersects(area) {
                continue;
            }
            match &item.kind {
                Kind::Opaque => return None,
                Kind::Shape { clip, shape } => items.push(SnapItem::Shape { clip: *clip, shape: shape.clone() }),
                Kind::Glass { serial, clip, rect, radius, mat } => {
                    let version = self.painted.get(serial).copied().unwrap_or(0);
                    items.push(SnapItem::Glass { clip: *clip, rect: *rect, radius: *radius, mat: *mat, version });
                }
            }
        }
        Some(Snapshot { epoch: self.epoch, items })
    }

    /// Notes that glass `serial` drew, this frame, from the capture of version `version`
    /// (unique per capture; a glass that captured for itself alone gets a fresh one).
    pub(crate) fn painted(&mut self, serial: u64, version: u64) {
        self.drawn = true;
        self.painted.insert(serial, version);
    }
}

/// Feeds each frame's output to its [`Tracker`]; [`crate::install`] adds it to the context.
pub(crate) struct Plugin {
    pub(crate) tracker: Arc<Mutex<Tracker>>,
    /// Whether glass was on as the pass ended: off, the output isn't looked at.
    enabled: bool,
    /// Whether an output went unread while glass was off.
    skipped: bool,
}

impl Plugin {
    pub(crate) fn new(tracker: Arc<Mutex<Tracker>>) -> Self {
        Self { tracker, enabled: false, skipped: false }
    }

    /// The tracker of the plugin `ctx` has, adding one if it has none.
    pub(crate) fn tracker(ctx: &Context) -> Arc<Mutex<Tracker>> {
        if let Some(tracker) = ctx.with_plugin(|p: &mut Self| p.tracker.clone()) {
            return tracker;
        }
        let tracker = Arc::new(Mutex::new(Tracker::default()));
        ctx.add_plugin(Self::new(tracker.clone()));
        tracker
    }
}

impl egui::Plugin for Plugin {
    fn debug_name(&self) -> &'static str {
        "egui_glass::backdrop"
    }

    fn on_end_pass(&mut self, ctx: &Context) {
        self.enabled = crate::is_enabled(ctx);
        let ppp = ctx.pixels_per_point();
        let tess = ctx.tessellation_options(|o| *o);
        if let Ok(mut t) = self.tracker.lock() {
            t.note_pass(ppp, &tess);
        }
    }

    fn output_hook(&mut self, output: &mut FullOutput) {
        if !self.enabled {
            // Texture updates in this output go unseen: pixels may change behind the shapes.
            self.skipped = true;
            return;
        }
        let textures_changed = !output.textures_delta.is_empty();
        let skipped = std::mem::take(&mut self.skipped);
        if let Ok(mut t) = self.tracker.lock() {
            if skipped {
                t.invalidate();
            }
            t.set_output(&output.shapes, textures_changed);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use egui::epaint::{Mesh, PaintCallback};
    use egui::{Color32, CornerRadius, Pos2, Stroke, vec2};

    use super::*;
    use crate::restyle::{self, Call};

    fn screen() -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0))
    }

    fn cs(shape: Shape) -> ClippedShape {
        ClippedShape { clip_rect: screen(), shape }
    }

    fn glass(rect: Rect) -> Shape {
        let mat = Material::REGULAR;
        let call = Call { rect, draw: crate::geometry::draw_rect(rect, &mat), radius: 8.0, mat, planned: None, serial: 0 };
        restyle::callback(call, None)
    }

    fn serial_of(shape: &Shape) -> u64 {
        let Shape::Callback(cb) = shape else { panic!("not a callback") };
        restyle::find(cb).expect("glass").0.serial
    }

    fn rect_at(x: f32, y: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), vec2(100.0, 100.0))
    }

    fn fill(rect: Rect, color: Color32) -> Shape {
        Shape::rect_filled(rect, CornerRadius::ZERO, color)
    }

    fn area() -> Rect {
        rect_at(200.0, 200.0).expand(30.0)
    }

    /// Runs `frame1` then `frame2` (each: the shapes before the glass, the glass, the shapes
    /// after) through one tracker and returns the snapshots of each frame's glass.
    fn two(frame1: impl FnOnce(&mut Tracker) -> Vec<Shape>, frame2: impl FnOnce(&mut Tracker) -> Vec<Shape>) -> (Option<Snapshot>, Option<Snapshot>) {
        let mut t = Tracker::default();
        let run = |f: &mut dyn FnMut(&mut Tracker) -> Vec<Shape>, t: &mut Tracker| {
            let shapes = f(t);
            t.set_output(&shapes.iter().cloned().map(cs).collect::<Vec<_>>(), false);
            let serial =
                shapes.iter().rev().find_map(|s| matches!(s, Shape::Callback(cb) if restyle::find(cb).is_some()).then(|| serial_of(s))).unwrap();
            t.snapshot(serial, area())
        };
        let mut f1 = Some(frame1);
        let mut f2 = Some(frame2);
        let a = run(&mut |t| (f1.take().unwrap())(t), &mut t);
        let b = run(&mut |t| (f2.take().unwrap())(t), &mut t);
        (a, b)
    }

    fn standard(color: Color32) -> Vec<Shape> {
        vec![fill(rect_at(210.0, 210.0), color), Shape::circle_filled(Pos2::new(250.0, 250.0), 20.0, Color32::BLUE), glass(rect_at(200.0, 200.0))]
    }

    #[test]
    fn unchanged_backdrop_snapshots_equal() {
        let (a, b) = two(|_| standard(Color32::RED), |_| standard(Color32::RED));
        let (a, b) = (a.expect("first"), b.expect("second"));
        assert_eq!(a, b);
    }

    #[test]
    fn a_change_under_the_glass_is_seen() {
        let (a, b) = two(|_| standard(Color32::RED), |_| standard(Color32::GREEN));
        assert_ne!(a.unwrap(), b.unwrap());
    }

    #[test]
    fn changes_elsewhere_are_ignored() {
        let with = |color| {
            let mut v = vec![fill(rect_at(600.0, 450.0), color)];
            v.extend(standard(Color32::RED));
            v
        };
        let (a, b) = two(|_| with(Color32::RED), |_| with(Color32::GREEN));
        assert_eq!(a.unwrap(), b.unwrap());
    }

    #[test]
    fn shapes_after_the_glass_are_ignored() {
        let with = |color| {
            let mut v = standard(Color32::RED);
            v.push(fill(rect_at(210.0, 210.0), color));
            v
        };
        let (a, b) = two(|_| with(Color32::RED), |_| with(Color32::GREEN));
        assert_eq!(a.unwrap(), b.unwrap());
    }

    #[test]
    fn clipped_away_shapes_are_ignored() {
        let frame = |color| {
            let far = Rect::from_min_size(Pos2::new(600.0, 400.0), vec2(50.0, 50.0));
            let mut t = Tracker::default();
            let g = glass(rect_at(200.0, 200.0));
            let shapes = vec![ClippedShape { clip_rect: far, shape: fill(rect_at(210.0, 210.0), color) }, cs(g.clone())];
            t.set_output(&shapes, false);
            t.snapshot(serial_of(&g), area()).unwrap()
        };
        assert_eq!(frame(Color32::RED), frame(Color32::GREEN));
    }

    #[test]
    fn foreign_callbacks_and_user_textures_cant_be_vouched_for() {
        let foreign = |r: Rect| Shape::Callback(PaintCallback { rect: r, callback: Arc::new(()) });
        let snap = |under: Shape| {
            let mut t = Tracker::default();
            let g = glass(rect_at(200.0, 200.0));
            t.set_output(&[cs(under), cs(g.clone())], false);
            t.snapshot(serial_of(&g), area())
        };
        assert!(snap(foreign(rect_at(210.0, 210.0))).is_none(), "a foreign callback under the glass");
        assert!(snap(foreign(rect_at(600.0, 450.0))).is_some(), "a foreign callback outside the area");
        let mut mesh = Mesh::with_texture(TextureId::User(1));
        mesh.add_rect_with_uv(rect_at(210.0, 210.0), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        assert!(snap(Shape::mesh(mesh)).is_none(), "a user texture under the glass");
    }

    #[test]
    fn epoch_bumps_make_snapshots_unequal() {
        let opts = TessellationOptions::default();
        let run = |between: &dyn Fn(&mut Tracker), textures_changed: bool| {
            let mut t = Tracker::default();
            t.note_pass(1.0, &opts);
            let shapes = standard(Color32::RED);
            let g = shapes[2].clone();
            t.set_output(&shapes.iter().cloned().map(cs).collect::<Vec<_>>(), false);
            let a = t.snapshot(serial_of(&g), area()).unwrap();
            between(&mut t);
            let shapes = standard(Color32::RED);
            let g = shapes[2].clone();
            t.set_output(&shapes.iter().cloned().map(cs).collect::<Vec<_>>(), textures_changed);
            (a, t.snapshot(serial_of(&g), area()).unwrap())
        };
        let (a, b) = run(&|_| {}, true);
        assert_ne!(a, b, "textures changed");
        let (a, b) = run(&|t| t.invalidate(), false);
        assert_ne!(a, b, "invalidate");
        let (a, b) = run(&|t| t.note_pass(2.0, &opts), false);
        assert_ne!(a, b, "ppp changed");
        let (a, b) = run(&|t| t.note_pass(1.0, &opts), false);
        assert_eq!(a, b, "same ppp and options");
    }

    #[test]
    fn glass_behind_glass_counts_by_its_version() {
        let run = |v1: Option<u64>, v2: Option<u64>| {
            let mut t = Tracker::default();
            let mut snaps = Vec::new();
            for v in [v1, v2] {
                let (back, front) = (glass(rect_at(200.0, 200.0)), glass(rect_at(220.0, 220.0)));
                t.set_output(&[cs(back.clone()), cs(front.clone())], false);
                if let Some(v) = v {
                    t.painted(serial_of(&back), v);
                }
                snaps.push(t.snapshot(serial_of(&front), area()).unwrap());
            }
            snaps[0] == snaps[1]
        };
        assert!(run(Some(7), Some(7)), "same version");
        assert!(!run(Some(7), Some(8)), "new version");
        assert!(run(None, None), "never painted: 0 both");
    }

    #[test]
    fn glass_not_in_the_frame_has_no_snapshot() {
        let mut t = Tracker::default();
        let old = glass(rect_at(200.0, 200.0));
        t.set_output(&[cs(old.clone())], false);
        assert!(t.snapshot(serial_of(&old), area()).is_some());
        let new = glass(rect_at(200.0, 200.0));
        t.set_output(&[cs(new)], false);
        assert!(t.snapshot(serial_of(&old), area()).is_none(), "glass of an older frame");
        assert!(t.snapshot(u64::MAX, area()).is_none(), "unknown serial");
    }

    #[test]
    fn same_galley_is_equal_without_walking_it() {
        let ctx = Context::default();
        let (mut one, mut other) = (None, None);
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.fonts_mut(|f| {
                let font = egui::FontId::proportional(14.0);
                one = Some(f.layout_no_wrap("hello".into(), font.clone(), Color32::WHITE));
                other = Some(f.layout_no_wrap("goodbye".into(), font, Color32::WHITE));
            });
        });
        let (one, other) = (one.unwrap(), other.unwrap());
        let text =
            |galley: &Arc<egui::Galley>| vec![Shape::galley(Pos2::new(210.0, 210.0), galley.clone(), Color32::WHITE), glass(rect_at(200.0, 200.0))];
        let run = |a: &Arc<egui::Galley>, b: &Arc<egui::Galley>| {
            let (x, y) = two(|_| text(a), |_| text(b));
            x.unwrap() == y.unwrap()
        };
        assert!(run(&one, &one), "the same galley");
        assert!(!run(&one, &other), "different text");
    }

    #[test]
    fn no_glass_keeps_nothing() {
        let mut t = Tracker::default();
        t.set_output(
            &[cs(fill(rect_at(0.0, 0.0), Color32::RED)), cs(Shape::LineSegment { points: [Pos2::ZERO, Pos2::new(5.0, 5.0)], stroke: Stroke::NONE })],
            false,
        );
        assert!(t.items.is_empty());
        assert!(t.glass.is_empty());
        t.painted(0, 1);
        t.set_output(&[], false);
        assert_eq!(t.frame(), 1, "a painted frame still counts");
    }

    #[test]
    fn plugin_reads_outputs_only_while_glass_is_on() {
        let ctx = Context::default();
        let t = Plugin::tracker(&ctx);
        assert!(Arc::ptr_eq(&t, &Plugin::tracker(&ctx)), "one tracker per context");
        let pass = || {
            ctx.run(Default::default(), |ctx| {
                let p = ctx.layer_painter(egui::LayerId::background());
                restyle::testing::paint(&p, rect_at(200.0, 200.0), 8.0, &Material::REGULAR);
            })
        };
        let out = pass();
        let serial = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Callback(cb) => restyle::find(cb).map(|(c, _)| c.serial),
                _ => None,
            })
            .expect("a glass in the output");
        assert!(t.lock().unwrap().snapshot(serial, area()).is_some());
        t.lock().unwrap().painted(serial, 1);
        pass();
        assert_eq!(t.lock().unwrap().frame(), 1, "the first output is read");
        t.lock().unwrap().painted(serial, 1);
        crate::set_enabled(&ctx, false);
        pass();
        assert_eq!(t.lock().unwrap().frame(), 1, "glass off: output not read");
    }

    #[test]
    fn a_discarded_pass_does_not_count_a_frame() {
        let mut t = Tracker::default();
        let g = glass(rect_at(200.0, 200.0));
        t.set_output(&[cs(g.clone())], false);
        t.painted(serial_of(&g), 1);
        t.set_output(&[cs(g)], false);
        assert_eq!(t.frame(), 1, "one painted frame");
        t.set_output(&[], false);
        assert_eq!(t.frame(), 1, "nothing painted since: not a frame");
    }

    fn scene_snapshot(ctx: &Context, t: &Mutex<Tracker>) -> Snapshot {
        let out = ctx.run(Default::default(), |ctx| {
            let p = ctx.layer_painter(egui::LayerId::background());
            p.add(fill(rect_at(210.0, 210.0), Color32::RED));
            restyle::testing::paint(&p, rect_at(200.0, 200.0), 8.0, &Material::REGULAR);
        });
        let serial = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Callback(cb) => restyle::find(cb).map(|(c, _)| c.serial),
                _ => None,
            })
            .expect("a glass in the output");
        t.lock().unwrap().snapshot(serial, area()).expect("snapshot")
    }

    #[test]
    fn turning_glass_back_on_invalidates() {
        let ctx = Context::default();
        let t = Plugin::tracker(&ctx);
        let first = scene_snapshot(&ctx, &t);
        assert_eq!(first, scene_snapshot(&ctx, &t), "no off pass: equal");
        crate::set_enabled(&ctx, false);
        let _ = ctx.run(Default::default(), |_| {});
        crate::set_enabled(&ctx, true);
        assert_ne!(first, scene_snapshot(&ctx, &t), "an output went unread in between");
    }

    #[test]
    fn underlined_text_area_covers_its_underline() {
        let ctx = Context::default();
        let mut galley = None;
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.fonts_mut(|f| galley = Some(f.layout_no_wrap("hello".into(), egui::FontId::proportional(14.0), Color32::WHITE)));
        });
        let galley = galley.unwrap();
        let pos = Pos2::new(210.0, 210.0);
        let text_bottom = Shape::galley(pos, galley.clone(), Color32::WHITE).visual_bounding_rect().max.y;
        // Only the underline (4 wide, along the row's bottom) reaches this far down.
        let area = Rect::from_min_size(Pos2::new(215.0, text_bottom + 0.5), vec2(5.0, 0.5));
        let frame = |color| {
            let mut text = egui::epaint::TextShape::new(pos, galley.clone(), Color32::WHITE);
            text.underline = Stroke::new(4.0, color);
            let mut t = Tracker::default();
            let g = glass(rect_at(200.0, 300.0));
            t.set_output(&[cs(Shape::Text(text)), cs(g.clone())], false);
            t.snapshot(serial_of(&g), area).expect("snapshot")
        };
        assert_ne!(frame(Color32::RED), frame(Color32::GREEN), "the underline is under the glass's area");
    }
}
