//! A pane's cached shapes, moved for one frame (a card gliding, zooming or being dragged).
//!
//! The cached meshes are shared (`Arc<Mesh>`), so moving them in place with
//! [`Shape::transform`] makes egui deep-copy each one into a new allocation every frame.
//! A layer transform (`Context::set_transform_layer`) does the same when the frame ends.
//! [`Moved`] instead writes the moved vertices into buffers it keeps from the frame before,
//! once egui has let go of them: one pass over the vertices, and no allocation.

use std::sync::Arc;

use egui::emath::TSTransform;
use egui::epaint::Vertex;
use egui::{Mesh, Shape};

/// The buffers one moving pane's meshes are copied into, kept between frames.
#[allow(dead_code)] // Used by draw.rs (part 2), which removes this line.
#[derive(Default)]
pub struct Moved {
    meshes: Vec<Arc<Mesh>>,
}

#[allow(dead_code)] // Used by draw.rs (part 2), which removes this line.
impl Moved {
    /// `shapes` moved by `t`, appended to `out` in order. Meshes are written into the kept
    /// buffers (a new one only where egui still holds last frame's, or there are more meshes
    /// than before); other shapes are cloned and transformed.
    pub fn transform(&mut self, shapes: &[Shape], t: TSTransform, out: &mut Vec<Shape>) {
        let mut next = 0;
        for shape in shapes {
            let Shape::Mesh(src) = shape else {
                let mut s = shape.clone();
                s.transform(t);
                out.push(s);
                continue;
            };
            if next == self.meshes.len() {
                self.meshes.push(Arc::new(Mesh::default()));
            }
            let slot = &mut self.meshes[next];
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
        self.meshes.truncate(next);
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

    /// Once egui has dropped last frame's shapes, the next frame writes into the same
    /// buffers; while it still holds them, a new buffer is made and the shared one is untouched.
    #[test]
    fn reuses_the_buffers_egui_let_go_of() {
        let shapes = vec![mesh(), mesh()];
        let mut moved = Moved::default();
        let ptrs =
            |out: &[Shape]| out.iter().map(|s| if let Shape::Mesh(m) = s { m.vertices.as_ptr() } else { std::ptr::null() }).collect::<Vec<_>>();

        let mut out = Vec::new();
        moved.transform(&shapes, TSTransform::from_translation(Vec2::X), &mut out);
        let first = ptrs(&out);
        out.clear(); // egui is done with the frame
        moved.transform(&shapes, TSTransform::from_translation(Vec2::Y), &mut out);
        assert_eq!(ptrs(&out), first, "a buffer was allocated again");

        let held = out.clone(); // egui still holds these
        out.clear();
        moved.transform(&shapes, TSTransform::from_translation(Vec2::X), &mut out);
        assert_ne!(ptrs(&out), first);
        assert_eq!(held, {
            let mut again = Vec::new();
            Moved::default().transform(&shapes, TSTransform::from_translation(Vec2::Y), &mut again);
            again
        });
    }
}
