//! Moving panes and pins about: drops, swaps and splits.

use crate::app::PANE_GAP;
use crate::app::workspace::layout::{self, Node};
use crate::app::workspace::panes::pins::bands::{Parts, row, trade};
use crate::app::workspace::panes::pins::{Pins, Room, SLACK, axis_of, rect_in};
use crate::pane::{Axis, Direction, PaneId};

impl Pins {
    /// Move `pane` to the `dir` side of `target`, both in `root`. A pinned pane stays along a
    /// whole side: the one it is dropped on, else the nearest; dropped before or after a pane
    /// sharing its band, it moves along the band. Another pane goes beside a pinned one as
    /// [`place_beside`](Self::place_beside) says. `false` (changing nothing) if it can't.
    pub(in crate::app) fn move_beside(&mut self, root: &mut Node, pane: PaneId, target: PaneId, dir: Direction, room: Room) -> bool {
        if pane == target || !root.contains(pane) || !root.contains(target) {
            return false;
        }
        if let Some(from) = self.position(pane) {
            return self.move_pin(root, from, target, dir, room);
        }
        if !self.contains(target) {
            return root.move_pane(pane, target, dir);
        }
        // Alone outside the bands, it is beside the pins already.
        let alone = matches!(self.outside(root), Some(Node::Leaf(p)) if p == pane);
        if alone && !self.joins_band(target, dir) {
            return false;
        }
        root.remove(pane) && self.place_beside(root, target, dir, pane, room)
    }

    /// [`move_beside`](Self::move_beside) for pin `from`.
    fn move_pin(&mut self, root: &mut Node, from: usize, target: PaneId, dir: Direction, room: Room) -> bool {
        let mut pin = self.0[from];
        let was = axis_of(pin.side);
        let mut others = self.clone();
        others.0.remove(from);
        let mut parts = self.parts(root);
        let in_band = parts.bands[from].contains(target);
        if in_band && axis_of(dir) != axis_of(pin.side) {
            let band = &mut parts.bands[from];
            band.remove(pin.pane);
            row(band, target, pin.side).wrap_edge(Node::Leaf(pin.pane), dir, 0.5);
            return self.put_together(root, parts);
        }
        let at = if let Some(t) = others.position(target) {
            // Just inside the other pin on its inner edge, else around it.
            let side = others.0[t].side;
            let inside = dir == side.opposite();
            pin.side = if inside { side } else { dir };
            t + usize::from(inside)
        } else {
            let Some(side) = self.own(root).and_then(|own| others.landing_side(&own, target, dir, room)) else { return false };
            pin.side = side;
            others.0.len()
        };
        others.0.insert(at, pin);
        if axis_of(pin.side) != was {
            others.fit(at);
        }
        if in_band {
            // Beside the panes that shared its band, not with them: it leaves them first.
            let mut without = self.clone();
            without.0.remove(from);
            without.relay(self, root);
            others.relay(&without, root);
        } else {
            others.relay(self, root);
        }
        *self = others;
        true
    }

    /// Set `root` to the tree of `parts`.
    fn put_together(&self, root: &mut Node, parts: Parts) -> bool {
        let tree = self.join(parts);
        tree.map(|tree| *root = tree).is_some()
    }

    /// The side for a pin (not in the list now) dropped on the `dir` side of `target`, one of
    /// the tab's `own` panes: `dir` if `target` reaches that side, else the nearest.
    fn landing_side(&self, own: &Node, target: PaneId, dir: Direction, room: Room) -> Option<Direction> {
        let area = self.own_area(room);
        let r = rect_in(own, target, area)?;
        let mut half = r;
        let to_edge = match dir {
            Direction::Left => {
                half.max.x = r.center().x;
                r.left() - area.left()
            }
            Direction::Right => {
                half.min.x = r.center().x;
                area.right() - r.right()
            }
            Direction::Up => {
                half.max.y = r.center().y;
                r.top() - area.top()
            }
            Direction::Down => {
                half.min.y = r.center().y;
                area.bottom() - r.bottom()
            }
        };
        if to_edge <= SLACK {
            return Some(dir);
        }
        layout::edge_placement(half, area, room.stacks).map(|(side, _)| side)
    }

    /// Exchange `a` and `b`, both in `root`. Two pinned panes trade places and sizes. A pinned
    /// one and a pane sharing its band trade places along it. It can't take the place of another: it goes to side `toward`, else to the
    /// one nearest the other pane (across the window from one that fills the space). `false`
    /// (changing nothing) if that leaves it where it is.
    pub(in crate::app) fn swap(&mut self, root: &mut Node, a: PaneId, b: PaneId, toward: Option<Direction>, room: Room) -> bool {
        if a == b || !root.contains(a) || !root.contains(b) {
            return false;
        }
        let old = self.clone();
        let (i, other) = match (self.position(a), self.position(b)) {
            (None, None) => return root.swap(a, b),
            (Some(i), Some(j)) => {
                (self.0[i].pane, self.0[j].pane) = (b, a);
                self.relay(&old, root);
                return true;
            }
            (Some(i), None) => (i, b),
            (None, Some(i)) => (i, a),
        };
        let was = self.0[i].side;
        let mut parts = self.parts(root);
        if parts.bands[i].contains(other) {
            trade(&mut parts.bands[i], self.0[i].pane, other, was);
            return self.put_together(root, parts);
        }
        let side = toward.unwrap_or_else(|| {
            let area = self.own_area(room);
            let slot = self.own(root).and_then(|own| rect_in(&own, other, area));
            slot.and_then(|r| layout::edge_placement(r, area, room.stacks)).map_or(was.opposite(), |(side, _)| side)
        });
        if side == was {
            return false;
        }
        self.0[i].side = side;
        if axis_of(side) != axis_of(was) {
            self.fit(i);
        }
        self.relay(&old, root);
        true
    }

    /// The pane outside the bands that stands in for `target` when something is to go beside
    /// it but not in its band: `target` itself, or for a pinned pane, the one next to it.
    /// `None` if the tab has no panes there.
    pub(in crate::app) fn stand_in(&self, root: &Node, target: PaneId, room: Room) -> Option<PaneId> {
        let Some(i) = self.position(target) else { return Some(target) };
        let outside = self.outside(root)?;
        let mut rects = Vec::new();
        root.layout(room.area, PANE_GAP, &mut rects, &mut Vec::new());
        rects.retain(|&(p, _)| p == target || outside.contains(p));
        layout::neighbor(&rects, target, self.0[i].side.opposite()).or_else(|| outside.iter().next())
    }

    /// Where a pane sent to the `dir` side of `target`, but not dropped on that edge, goes:
    /// beside a pinned pane that is outside its band, next to it.
    pub(in crate::app) fn outside_beside(&self, root: &Node, target: PaneId, dir: Direction, room: Room) -> (PaneId, Direction) {
        let Some((side, _)) = self.place(target) else { return (target, dir) };
        match self.stand_in(root, target, room) {
            Some(own) => (own, if axis_of(dir) == axis_of(side) { side } else { dir }),
            None => (target, side.opposite()),
        }
    }

    /// Whether the `dir` side of `target` is in the band of a pin, `target` being that pin.
    fn joins_band(&self, target: PaneId, dir: Direction) -> bool {
        self.place(target).is_some_and(|(side, _)| axis_of(dir) != axis_of(side))
    }

    /// Add `new` to `root` on the `dir` side of `target`. Before or after a pinned pane along
    /// its band, it shares the band, half each. On its other sides, it goes outside the bands,
    /// next to it.
    pub(in crate::app) fn place_beside(&self, root: &mut Node, target: PaneId, dir: Direction, new: PaneId, room: Room) -> bool {
        if !self.contains(target) || self.joins_band(target, dir) {
            return root.insert(target, dir, new);
        }
        let (beside, dir) = self.outside_beside(root, target, dir, room);
        if beside == target {
            self.fill(root, new);
            return true;
        }
        root.insert(beside, dir, new)
    }

    /// Add `new` to `root` by splitting `target` along `axis`, and return the pane that was
    /// split. A pinned pane isn't: the one standing in for it is, or with none, `new` gets the
    /// space the bands leave (`None`).
    pub(in crate::app) fn split(&self, root: &mut Node, target: PaneId, axis: Axis, new: PaneId, room: Room) -> Option<PaneId> {
        let own = self.stand_in(root, target, room);
        match own {
            Some(own) => {
                root.split(own, axis, new);
            }
            None => self.fill(root, new),
        }
        own
    }
}
