//! Glass as a paint callback that the code which moves, fades or replays shapes can still
//! reach. A callback is opaque to egui: `adjust_colors` can't fade it, and a translate moves
//! only its rect. So every glass callback this crate makes is recorded here (weakly, for as long
//! as a copy of its shape lives), and:
//!
//! - it draws where its callback's rect is when it is drawn ([`Call::follow`]), so a shape
//!   moved or scaled after it was painted takes its glass along;
//! - [`restyle`] gives it an opacity, and drops its planned capture sharing, for a transition
//!   that fades it or draws it in a later pass than it was painted in;
//! - [`glass_in`] reads it back, for tests.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use egui::{PaintCallback, Painter, Rect, Shape};

use crate::Material;

/// The renderer a glass callback draws with. Without the `glow` feature there is none.
#[cfg(feature = "glow")]
pub(crate) type Renderer = Arc<Mutex<crate::gl::Renderer>>;
#[cfg(not(feature = "glow"))]
#[derive(Clone)]
pub(crate) enum Renderer {}

/// What one glass callback draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Call {
    /// The glass's outline, in points, where its callback's rect is `draw`.
    pub(crate) rect: Rect,
    /// The callback's rect as made: the outline grown by the shadow (`geometry::draw_rect`).
    pub(crate) draw: Rect,
    pub(crate) radius: f32,
    pub(crate) mat: Material,
    /// The pass the renderer planned it in and its number there, so it can share a capture
    /// with the glass painted next to it (`Quality::Mobile`). `None`: it captures alone.
    pub(crate) planned: Option<(u64, usize)>,
    /// Which glass this is, unique per callback: [`callback`] sets it, so make it 0. The
    /// renderer finds the glass in the frame's shapes by it (see `crate::backdrop`).
    pub(crate) serial: u64,
}

impl Call {
    /// The outline and corner radius where the callback's rect is now `viewport`: moved, and
    /// scaled, with it.
    pub(crate) fn follow(&self, viewport: Rect) -> (Rect, f32) {
        if viewport == self.draw {
            return (self.rect, self.radius);
        }
        let scale = if self.draw.width() > 0.0 { viewport.width() / self.draw.width() } else { 1.0 };
        let min = viewport.min + (self.rect.min - self.draw.min) * scale;
        (Rect::from_min_size(min, self.rect.size() * scale), self.radius * scale)
    }
}

/// One recorded glass callback.
struct Entry {
    callback: Weak<dyn Any + Send + Sync>,
    call: Call,
    renderer: Option<Renderer>,
}

/// Every glass callback with a live shape (and some dead ones, until the next prune).
struct Registry {
    entries: Vec<Entry>,
    /// Prune when this many are recorded.
    cap: usize,
}

const MIN_CAP: usize = 64;

static REGISTRY: Mutex<Registry> = Mutex::new(Registry { entries: Vec::new(), cap: MIN_CAP });

fn record(callback: &Arc<dyn Any + Send + Sync>, call: Call, renderer: Option<Renderer>) {
    let Ok(mut reg) = REGISTRY.lock() else { return };
    if reg.entries.len() >= reg.cap {
        reg.entries.retain(|e| e.callback.strong_count() > 0);
        reg.cap = (reg.entries.len() * 2).max(MIN_CAP);
    }
    reg.entries.push(Entry { callback: Arc::downgrade(callback), call, renderer });
}

/// The recorded glass `cb` draws, if it is one. An entry's `Weak` keeps its allocation, so a
/// live callback at the same address is that very callback.
pub(crate) fn find(cb: &PaintCallback) -> Option<(Call, Option<Renderer>)> {
    let reg = REGISTRY.lock().ok()?;
    let ptr = Arc::as_ptr(&cb.callback);
    reg.entries.iter().rev().find(|e| std::ptr::addr_eq(e.callback.as_ptr(), ptr)).map(|e| (e.call, e.renderer.clone()))
}

/// The glass callback shape for `call`, drawn by `renderer`; with none it draws nothing (for
/// tests without GL).
pub(crate) fn callback(call: Call, renderer: Option<Renderer>) -> Shape {
    static SERIAL: AtomicU64 = AtomicU64::new(1);
    let call = Call { serial: SERIAL.fetch_add(1, Ordering::Relaxed), ..call };
    let cb = make(call, renderer.clone());
    record(&cb, call, renderer);
    Shape::Callback(PaintCallback { rect: call.draw, callback: cb })
}

#[cfg(feature = "glow")]
fn make(call: Call, renderer: Option<Renderer>) -> Arc<dyn Any + Send + Sync> {
    Arc::new(egui_glow::CallbackFn::new(move |info, p| {
        let Some(renderer) = &renderer else { return };
        let (rect, radius) = call.follow(info.viewport);
        if let Ok(mut r) = renderer.lock() {
            r.paint(&info, p, call.serial, call.planned, rect, radius, &call.mat);
        }
    }))
}

#[cfg(not(feature = "glow"))]
fn make(_call: Call, _renderer: Option<Renderer>) -> Arc<dyn Any + Send + Sync> {
    Arc::new(())
}

/// One glass in a shape, as [`glass_in`] finds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    /// Where its outline draws, following its callback's rect.
    pub rect: Rect,
    /// Its corner radius, scaled with its callback's rect.
    pub radius: f32,
    /// Its opacity: its material's, with the painter's and every [`restyle`] multiplied in.
    pub opacity: f32,
    /// The pass it was planned in and its number there, while it may share its backdrop
    /// capture with the glass painted next to it; `None` once [`restyle`]d.
    pub planned: Option<(u64, usize)>,
}

/// The glass this crate drew in `shape` (inside `Shape::Vec`s too), in paint order. The
/// [`fallback`](crate::fallback) is plain shapes, not listed here.
pub fn glass_in(shape: &Shape) -> Vec<Glass> {
    let mut out = Vec::new();
    collect(shape, &mut out);
    out
}

fn collect(shape: &Shape, out: &mut Vec<Glass>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
        Shape::Callback(cb) => {
            if let Some((call, _)) = find(cb) {
                let (rect, radius) = call.follow(cb.rect);
                out.push(Glass { rect, radius, opacity: call.mat.opacity, planned: call.planned });
            }
        }
        _ => {}
    }
}

/// Restyles the glass in `shape` (inside `Shape::Vec`s too) the way a transition restyles
/// the shapes around it: its opacity times `alpha` (gone at 0), as `adjust_colors` does to
/// their colors, which can't reach a paint callback. Other shapes are left as they are, so
/// fade those as well.
///
/// The glass keeps to where its callback's rect is now, and captures its backdrop on its
/// own: call this on glass drawn in a later pass than it was painted in (a sheet replayed
/// from an earlier frame), whose planned place among the other glass is stale.
pub fn restyle(shape: &mut Shape, alpha: f32) {
    match shape {
        Shape::Vec(shapes) => shapes.iter_mut().for_each(|s| restyle(s, alpha)),
        Shape::Callback(cb) => {
            let Some((call, renderer)) = find(cb) else { return };
            let opacity = call.mat.opacity * alpha.clamp(0.0, 1.0);
            if opacity <= 0.0 {
                *shape = Shape::Noop;
                return;
            }
            let (rect, radius) = call.follow(cb.rect);
            let mat = Material { opacity, ..call.mat };
            *shape = callback(Call { rect, draw: cb.rect, radius, mat, planned: None, serial: 0 }, renderer);
        }
        _ => {}
    }
}

/// Glass that draws nothing, for testing code that moves or fades glass without a GL context.
#[doc(hidden)]
pub mod testing {
    use super::*;

    /// Paints glass at `rect` as [`crate::paint`] does with a renderer installed (the
    /// painter's opacity in its material, planned in this pass at its paint-list index), with
    /// a callback that draws nothing.
    pub fn paint(painter: &Painter, rect: Rect, radius: f32, mat: &Material) {
        let mut mat = *mat;
        mat.opacity *= painter.opacity();
        if mat.opacity <= 0.0 {
            return;
        }
        let idx = painter.add(Shape::Noop);
        let planned = Some((painter.ctx().cumulative_pass_nr(), idx.0));
        let call = Call { rect, draw: crate::geometry::draw_rect(rect, &mat), radius, mat, planned, serial: 0 };
        painter.set(idx, callback(call, None));
    }
}

#[cfg(test)]
mod tests {
    use egui::{Context, LayerId, pos2, vec2};

    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 100.0))
    }

    /// The shapes `f` paints in one pass.
    fn painted(mut f: impl FnMut(&Painter)) -> Vec<Shape> {
        let ctx = Context::default();
        let out = ctx.run(egui::RawInput::default(), |ctx| f(&ctx.layer_painter(LayerId::background())));
        out.shapes.into_iter().map(|s| s.shape).collect()
    }

    #[test]
    fn glass_takes_the_painters_opacity_and_its_slot() {
        let shapes = painted(|p| {
            p.add(Shape::Noop);
            let mut p = p.clone();
            p.set_opacity(0.5);
            testing::paint(&p, rect(), 12.0, &Material::REGULAR);
        });
        let glass = glass_in(&Shape::Vec(shapes));
        assert_eq!(glass.len(), 1);
        assert_eq!(glass[0].rect, rect());
        assert_eq!(glass[0].radius, 12.0);
        assert_eq!(glass[0].opacity, 0.5 * Material::REGULAR.opacity);
        assert_eq!(glass[0].planned.map(|(_, idx)| idx), Some(1));
    }

    #[test]
    fn glass_follows_its_callbacks_rect() {
        let mut shapes = Shape::Vec(painted(|p| testing::paint(p, rect(), 12.0, &Material::REGULAR)));
        shapes.translate(vec2(30.0, -5.0));
        assert_eq!(glass_in(&shapes)[0].rect, rect().translate(vec2(30.0, -5.0)));

        shapes.transform(egui::emath::TSTransform::from_scaling(2.0));
        let glass = glass_in(&shapes)[0];
        let want = Rect::from_min_size((rect().min + vec2(30.0, -5.0)) * 2.0, rect().size() * 2.0);
        assert!((glass.rect.min - want.min).length() < 1e-3 && (glass.rect.size() - want.size()).length() < 1e-3, "{glass:?}");
        assert_eq!(glass.radius, 24.0);
    }

    #[test]
    fn restyle_fades_moves_along_and_unplans_the_glass() {
        let mut shapes = Shape::Vec(painted(|p| testing::paint(p, rect(), 12.0, &Material::REGULAR)));
        shapes.translate(vec2(0.0, 40.0));
        restyle(&mut shapes, 0.25);
        let glass = glass_in(&shapes);
        assert_eq!(glass.len(), 1);
        assert_eq!(glass[0].rect, rect().translate(vec2(0.0, 40.0)));
        assert_eq!(glass[0].opacity, 0.25 * Material::REGULAR.opacity);
        assert_eq!(glass[0].planned, None);

        // Fades multiply, and moving it again still takes it along.
        restyle(&mut shapes, 0.5);
        shapes.translate(vec2(10.0, 0.0));
        let glass = glass_in(&shapes)[0];
        assert_eq!(glass.opacity, 0.125 * Material::REGULAR.opacity);
        assert_eq!(glass.rect, rect().translate(vec2(10.0, 40.0)));
    }

    #[test]
    fn restyle_to_zero_removes_the_glass_and_leaves_other_shapes() {
        let other = Shape::rect_filled(rect(), 4.0, egui::Color32::RED);
        let mut shapes = Shape::Vec(painted(|p| {
            testing::paint(p, rect(), 12.0, &Material::REGULAR);
            p.add(other.clone());
        }));
        restyle(&mut shapes, 0.0);
        assert!(glass_in(&shapes).is_empty());
        let Shape::Vec(v) = &shapes else { unreachable!() };
        assert_eq!(v, &[Shape::Noop, other]);
    }

    #[test]
    fn other_callbacks_are_not_glass() {
        let cb = PaintCallback { rect: rect(), callback: Arc::new(()) };
        let mut shape = Shape::Callback(cb.clone());
        assert!(glass_in(&shape).is_empty());
        restyle(&mut shape, 0.5);
        let Shape::Callback(after) = &shape else { panic!("not a callback: {shape:?}") };
        assert!(Arc::ptr_eq(&after.callback, &cb.callback));
    }
}
