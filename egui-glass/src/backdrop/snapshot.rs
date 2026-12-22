//! What a snapshot keeps of the shapes before a glass, and when two snapshots are equal: the
//! same pixels.

use std::sync::Arc;

use egui::{Rect, Shape};

use crate::Material;

/// One thing painted before a glass, as a snapshot keeps it.
#[derive(Clone, Debug)]
pub(super) enum SnapItem {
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
    pub(super) epoch: u64,
    pub(super) items: Vec<SnapItem>,
}

impl PartialEq for Snapshot {
    fn eq(&self, other: &Self) -> bool {
        self.epoch == other.epoch && self.items.len() == other.items.len() && self.items.iter().zip(&other.items).all(|(a, b)| a.same(b))
    }
}
