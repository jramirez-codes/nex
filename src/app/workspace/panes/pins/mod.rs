//! Where the pinned panes sit: one list for the window, which every tab's split tree is built
//! around. Each pin has a band along a whole side of what the pins before it leave, so the
//! first is outermost, and the tab's other panes fill what they all leave. The side, order and
//! thickness of the bands are the same in every tab: [`Pins::relay`] writes them into its tree.
//!
//! Within one tab, a band may also hold some of that tab's own panes, before or after the pin
//! along the band (above or below a pin on the right). Which ones, and how they split it, only
//! that tab's tree says. So whatever changes the list takes each tree apart as the old list
//! has it and builds it again with the new one; the panes of a band whose pin goes to another
//! side, or stops being one, stay in the tab, where they are, with its others.
//!
//! In a tab with nothing outside the bands, the innermost one fills what the others leave.
//!
//! Here: the list, and the places and sizes of the pins. `bands.rs` takes trees apart and
//! builds them; `moves.rs` moves panes and pins about.

mod bands;
mod moves;

use egui::{Pos2, Rect, Vec2};

use crate::app::PANE_GAP;
use crate::app::workspace::layout::{self, Node};
use crate::pane::{Axis, Direction, PaneId};

/// The least of the window, along its axis, that a pin is sized to, and that pins leave to a
/// tab's own panes.
const MIN_SHARE: f32 = 0.08;
/// The most of the window the pins along one axis take together.
const MAX_TOTAL: f32 = 1.0 - MIN_SHARE;
/// How close to an edge counts as touching it, in points.
const SLACK: f32 = 2.0;

/// One pinned pane's place, the same in every tab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) struct Pin {
    pub(in crate::app) pane: PaneId,
    /// The side of the window its band runs along.
    pub(in crate::app) side: Direction,
    /// How much of the window it takes across that side: of its width on the left or right,
    /// of its height along the top or bottom.
    pub(in crate::app) share: f32,
}

/// What places are worked out against.
#[derive(Clone, Copy, Debug)]
pub(in crate::app) struct Room {
    /// The pane area.
    pub(in crate::app) area: Rect,
    /// On a tie, a pane goes along the top or bottom rather than beside the others (mobile).
    pub(in crate::app) stacks: bool,
}

/// The pinned panes, outermost first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app) struct Pins(Vec<Pin>);

fn axis_of(side: Direction) -> Axis {
    match side {
        Direction::Left | Direction::Right => Axis::Horizontal,
        Direction::Up | Direction::Down => Axis::Vertical,
    }
}

/// Which child of a pin's split holds everything inside it (`true` = `b`).
fn inner_child(side: Direction) -> bool {
    matches!(side, Direction::Left | Direction::Up)
}

impl Pins {
    pub(in crate::app) fn ids(&self) -> Vec<PaneId> {
        self.0.iter().map(|p| p.pane).collect()
    }

    pub(in crate::app) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(in crate::app) fn contains(&self, id: PaneId) -> bool {
        self.position(id).is_some()
    }

    /// Which pin `id` is, counted from the outermost.
    pub(in crate::app) fn position(&self, id: PaneId) -> Option<usize> {
        self.0.iter().position(|p| p.pane == id)
    }

    /// Forget pin `id`; the others keep their places.
    pub(in crate::app) fn remove(&mut self, id: PaneId) {
        self.0.retain(|p| p.pane != id);
    }

    pub(in crate::app) fn clear(&mut self) {
        self.0.clear();
    }

    /// `root` without the pinned panes: the tab's own, if it has any.
    fn own(&self, root: &Node) -> Option<Node> {
        root.without(&|p| self.contains(p))
    }

    /// Each pin's share as drawn: its own, scaled down where the pins along an axis together
    /// ask for more than there is.
    fn shares(&self) -> Vec<f32> {
        let fit = |axis| {
            let total: f32 = self.0.iter().filter(|p| axis_of(p.side) == axis).map(|p| p.share).sum();
            if total > MAX_TOTAL { MAX_TOTAL / total } else { 1.0 }
        };
        let (h, v) = (fit(Axis::Horizontal), fit(Axis::Vertical));
        self.0.iter().map(|p| p.share * if axis_of(p.side) == Axis::Horizontal { h } else { v }).collect()
    }

    /// How much of the window the first `n` pins leave along `axis`.
    fn left_by(&self, n: usize, axis: Axis) -> f32 {
        let taken: f32 = self.0.iter().zip(self.shares()).take(n).filter(|(p, _)| axis_of(p.side) == axis).map(|(_, s)| s).sum();
        1.0 - taken
    }

    /// The space the pins leave the tab's own panes, sized as in `room`. Its position isn't
    /// kept: only where panes sit within it matters.
    fn own_area(&self, room: Room) -> Rect {
        let size = if room.area.is_positive() { room.area.size() } else { Vec2::splat(1000.0) };
        let n = self.0.len();
        Rect::from_min_size(Pos2::ZERO, size * Vec2::new(self.left_by(n, Axis::Horizontal), self.left_by(n, Axis::Vertical)))
    }

    /// Pin `id`, one of the own panes of the tab with tree `root`: along the side of them it
    /// is on (or nearest), as big as it is, inside the pins there are, which stay put. A pane
    /// that fills them goes to `default`, a side and a fraction of their space.
    pub(in crate::app) fn pin(&mut self, root: &Node, id: PaneId, room: Room, default: (Direction, f32)) {
        let Some(own) = self.own(root).filter(|own| own.contains(id)) else { return };
        let area = self.own_area(room);
        let placed = rect_in(&own, id, area).and_then(|r| {
            let (side, _) = layout::edge_placement(r, area, room.stacks)?;
            Some(match axis_of(side) {
                Axis::Horizontal => (side, r.width() / (area.width() - PANE_GAP)),
                Axis::Vertical => (side, r.height() / (area.height() - PANE_GAP)),
            })
        });
        let (side, frac) = placed.unwrap_or(default);
        self.push(id, side, frac);
    }

    /// Add pin `id` inside the others, taking `frac` of what they leave.
    fn push(&mut self, id: PaneId, side: Direction, frac: f32) {
        let share = frac * self.left_by(self.0.len(), axis_of(side));
        self.0.push(Pin { pane: id, side, share });
        self.fit(self.0.len() - 1);
    }

    /// Cap pin `i`, new along its axis, to what the others there leave, so they keep their
    /// sizes. Only where that is less than the least a pin gets do they all shrink (see
    /// [`shares`](Self::shares)).
    fn fit(&mut self, i: usize) {
        let axis = axis_of(self.0[i].side);
        let others: f32 = self.0.iter().enumerate().filter(|&(j, p)| j != i && axis_of(p.side) == axis).map(|(_, p)| p.share).sum();
        self.0[i].share = self.0[i].share.min(MAX_TOTAL - others).max(MIN_SHARE);
    }

    /// Whether every pin is drawn at the size it has, or one is at the least there is.
    #[cfg(test)]
    pub(in crate::app) fn sizes_hold(&self) -> bool {
        self.0.iter().zip(self.shares()).all(|(p, drawn)| {
            let least = self.0.iter().any(|o| axis_of(o.side) == axis_of(p.side) && o.share <= MIN_SHARE + 1e-4);
            least || (p.share - drawn).abs() < 1e-4
        })
    }

    /// The pins `ids` as the split trees of a session saved without their places have them. A pin goes where the
    /// first tree that says so has it (so pass the shown tab's first), and those no tree
    /// places go to `default`.
    pub(in crate::app) fn read<'a>(trees: impl IntoIterator<Item = &'a Node>, ids: &[PaneId], room: Room, default: (Direction, f32)) -> Self {
        let mut pins = Self::default();
        for tree in trees {
            pins.read_tree(tree, ids, room, default);
        }
        for &id in ids {
            if !pins.contains(id) {
                pins.push(id, default.0, default.1);
            }
        }
        pins
    }

    /// The pins with their places as a session saved them, outermost first.
    pub(in crate::app) fn placed(places: impl IntoIterator<Item = (PaneId, Direction, f32)>) -> Self {
        Self(places.into_iter().map(|(pane, side, share)| Pin { pane, side, share: share.clamp(MIN_SHARE, MAX_TOTAL) }).collect())
    }

    /// The side and share of pin `id`.
    pub(in crate::app) fn place(&self, id: PaneId) -> Option<(Direction, f32)> {
        self.0.iter().find(|p| p.pane == id).map(|p| (p.side, p.share))
    }

    fn read_tree(&mut self, tree: &Node, ids: &[PaneId], room: Room, default: (Direction, f32)) {
        let Some(mut node) = self.own(tree) else { return };
        // The pins already along a whole side, from the outside in.
        while let Node::Split { axis, ratio, a, b } = &node {
            let rank = |n: &Node| if let Node::Leaf(id) = n { ids.iter().position(|i| i == id) } else { None };
            let first = match (rank(a), rank(b)) {
                // Nothing but these two pins: the inner one fills the tab.
                (Some(ra), Some(rb)) => ra < rb,
                (Some(_), None) => true,
                (None, Some(_)) => false,
                (None, None) => break,
            };
            let (pin, frac, inner) = if first { (a, *ratio, b) } else { (b, 1.0 - ratio, a) };
            let side = match (axis, first) {
                (Axis::Horizontal, true) => Direction::Left,
                (Axis::Horizontal, false) => Direction::Right,
                (Axis::Vertical, true) => Direction::Up,
                (Axis::Vertical, false) => Direction::Down,
            };
            if let Node::Leaf(id) = **pin {
                self.push(id, side, frac);
            }
            node = (**inner).clone();
        }
        // Those in among the tab's own panes (sessions from before pins were shared). In a
        // tab with no panes of its own, the one filling it says nothing of its place.
        if node.without(&|p| ids.contains(&p)).is_some() {
            for &id in ids {
                self.pin(&node, id, room, default);
            }
        }
    }

    /// The pin whose band is split off at `path` in the tab's tree `root`, if one's is.
    fn at_path(&self, root: &Node, path: &[bool]) -> Option<usize> {
        // With nothing outside the bands, the innermost has no split of its own.
        let splits = self.0.len() - usize::from(self.outside(root).is_none());
        let along = path.len() < splits && path.iter().zip(&self.0).all(|(&step, pin)| inner_child(pin.side) == step);
        along.then_some(path.len())
    }

    /// Size the pin whose band is split off at `path` in `root` so that split has `ratio`, as
    /// far as the other pins (which keep their sizes) and the panes outside the bands leave
    /// room. `false` if that split isn't a pin's.
    pub(in crate::app) fn set_ratio(&mut self, root: &Node, path: &[bool], ratio: f32) -> bool {
        if self.is_empty() {
            return false;
        }
        let Some(i) = self.at_path(root, path) else { return false };
        let shares = self.shares();
        for (pin, share) in self.0.iter_mut().zip(shares) {
            pin.share = share;
        }
        let side = self.0[i].side;
        let axis = axis_of(side);
        let left = self.left_by(i, axis);
        let inside: f32 = self.0[i + 1..].iter().filter(|p| axis_of(p.side) == axis).map(|p| p.share).sum();
        let frac = if inner_child(side) { ratio } else { 1.0 - ratio };
        self.0[i].share = (frac * left).min(left - inside - MIN_SHARE).max(MIN_SHARE);
        true
    }
}

/// Where `id` is with `tree` laid out in `area`.
fn rect_in(tree: &Node, id: PaneId, area: Rect) -> Option<Rect> {
    let mut rects = Vec::new();
    tree.layout(area, PANE_GAP, &mut rects, &mut Vec::new());
    rects.into_iter().find(|(p, _)| *p == id).map(|(_, r)| r)
}
