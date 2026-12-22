//! An output's shapes flattened into the [`Item`]s the tracker keeps, each with the area it can
//! touch: what a snapshot is made of.

use std::collections::HashMap;

use egui::{Rect, Shape, TextureId};

use crate::Material;
use crate::restyle;

/// One shape of the latest output, flattened, with what it can touch.
#[derive(Clone, Debug)]
pub(super) struct Item {
    /// What it can touch: its bounds (grown for antialiasing) within its clip.
    pub(super) area: Rect,
    pub(super) kind: Kind,
}

#[derive(Clone, Debug)]
pub(super) enum Kind {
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

/// Adds the leaves of `shape` (clipped to `clip`) to `items` and `glass`.
pub(super) fn flatten(shape: &Shape, clip: Rect, items: &mut Vec<Item>, glass: &mut HashMap<u64, usize>) {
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
pub(super) fn reach(shape: &Shape) -> Rect {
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
pub(super) fn has_glass(shape: &Shape) -> bool {
    match shape {
        Shape::Callback(cb) => restyle::find(cb).is_some(),
        Shape::Vec(shapes) => shapes.iter().any(has_glass),
        _ => false,
    }
}
