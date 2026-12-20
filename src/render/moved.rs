//! A pane's cached shapes, moved for one frame (a card gliding, zooming or being dragged).
//!
//! The cached meshes are shared (`Arc<Mesh>`), so moving them in place with
//! [`Shape::transform`] makes egui deep-copy each one into a new allocation every frame.
//! A layer transform (`Context::set_transform_layer`) does the same when the frame ends.
//! [`Moved`] instead writes the moved vertices into buffers it keeps between frames: one
//! pass over the vertices, and no allocation.
//!
//! It keeps two sets and alternates between them. Last frame's set is still held for a
//! frame after egui draws it: `TabSwitch` keeps a copy of what the panes painted as the old
//! sheet of a possible tab switch, until it takes the next frame's. The set from two frames
//! ago has been let go of by everyone, so that is the one written into.

use std::sync::Arc;

use egui::emath::TSTransform;
use egui::epaint::Vertex;
use egui::{Mesh, Shape};

/// The buffers one moving pane's meshes are copied into, kept between frames: two sets,
/// used on alternate frames.
#[derive(Default)]
pub struct Moved {
    sets: [Vec<Arc<Mesh>>; 2],
    /// The set the next call writes into.
    next_set: usize,
}

impl Moved {
    /// `shapes` moved by `t`, appended to `out` in order. Call once per frame. Meshes are
    /// written into the set of buffers used two calls ago (a new buffer only where someone
    /// still holds that one, or there are more meshes than then); other shapes are cloned
    /// and transformed.
    pub fn transform(&mut self, shapes: &[Shape], t: TSTransform, out: &mut Vec<Shape>) {
        let meshes = &mut self.sets[self.next_set];
        self.next_set ^= 1;
        let mut next = 0;
        for shape in shapes {
            let Shape::Mesh(src) = shape else {
                let mut s = shape.clone();
                s.transform(t);
                out.push(s);
                continue;
            };
            if next == meshes.len() {
                meshes.push(Arc::new(Mesh::default()));
            }
            let slot = &mut meshes[next];
            next += 1;
            if Arc::get_mut(slot).is_none() {
                *slot = Arc::new(Mesh::default());
            }
            let Some(dst) = Arc::get_mut(slot) else { continue };
            dst.texture_id = src.texture_id;
            dst.indices.clear();
            dst.indices.extend_from_slice(&src.indices);
            dst.vertices.clear();
            dst.vertices.extend(src.vertices.iter().map(|v| Vertex { pos: t * v.pos, ..*v }));
            out.push(Shape::Mesh(slot.clone()));
        }
        meshes.truncate(next);
    }

    /// Every buffer of both sets, slot by slot: where its vertices are, how many it holds and
    /// how many it has room for. For tests that check the buffers are reused.
    #[cfg(test)]
    pub(crate) fn buffers(&self) -> Vec<Vec<(*const Vertex, usize, usize)>> {
        self.sets.iter().map(|set| set.iter().map(|m| (m.vertices.as_ptr(), m.vertices.len(), m.vertices.capacity())).collect()).collect()
    }
}

#[cfg(test)]
mod tests {
    use egui::{Color32, Pos2, Rect, Vec2};

    use super::*;

    fn mesh() -> Shape {
        let mut m = Mesh::default();
        m.add_colored_rect(Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(4.0, 2.0)), Color32::RED);
        Shape::mesh(m)
    }

    /// Moved as `Shape::transform` moves them.
    #[test]
    fn moves_shapes_like_shape_transform() {
        let shapes = vec![mesh(), Shape::rect_filled(Rect::from_min_size(Pos2::ZERO, Vec2::splat(3.0)), 0.0, Color32::BLUE), mesh()];
        let t = TSTransform::new(Vec2::new(5.0, -2.0), 1.5);
        let mut out = Vec::new();
        Moved::default().transform(&shapes, t, &mut out);
        let expected: Vec<Shape> = shapes
            .iter()
            .cloned()
            .map(|mut s| {
                s.transform(t);
                s
            })
            .collect();
        assert_eq!(out, expected);
    }

    /// Each call writes into the buffers of the call before last. Last call's are still
    /// held (by egui, then by the tab switch's copy of the frame), and stay untouched.
    #[test]
    fn reuses_the_buffers_of_two_frames_ago() {
        let shapes = vec![mesh(), mesh()];
        let mut moved = Moved::default();
        let ptrs =
            |out: &[Shape]| out.iter().map(|s| if let Shape::Mesh(m) = s { m.vertices.as_ptr() } else { std::ptr::null() }).collect::<Vec<_>>();
        let moved_by = |v: Vec2| {
            let mut out = Vec::new();
            Moved::default().transform(&shapes, TSTransform::from_translation(v), &mut out);
            out
        };

        // Frame by frame, each frame's shapes held until the end of the next one.
        let mut held: Option<Vec<Shape>> = None;
        let mut seen = Vec::new();
        for i in 0..6 {
            let v = Vec2::new(i as f32, 0.0);
            let mut out = Vec::new();
            moved.transform(&shapes, TSTransform::from_translation(v), &mut out);
            assert_eq!(out, moved_by(v));
            if let Some(last) = &held {
                assert_eq!(*last, moved_by(Vec2::new(i as f32 - 1.0, 0.0)), "last frame's shapes were overwritten");
            }
            seen.push(ptrs(&out));
            held = Some(out);
        }
        for i in 2..6 {
            assert_eq!(seen[i], seen[i - 2], "frame {i} allocated new buffers");
            assert_ne!(seen[i], seen[i - 1]);
        }
    }

    /// While someone still holds the set due to be written, a new buffer is made instead.
    #[test]
    fn buffers_still_held_are_not_written() {
        let shapes = vec![mesh()];
        let mut moved = Moved::default();
        let mut first = Vec::new();
        moved.transform(&shapes, TSTransform::from_translation(Vec2::X), &mut first);
        let mut second = Vec::new();
        moved.transform(&shapes, TSTransform::from_translation(Vec2::Y), &mut second);
        let mut third = Vec::new();
        moved.transform(&shapes, TSTransform::from_translation(Vec2::splat(5.0)), &mut third);
        let mut expected = Vec::new();
        Moved::default().transform(&shapes, TSTransform::from_translation(Vec2::X), &mut expected);
        assert_eq!(first, expected, "a held buffer was overwritten");
    }
}
