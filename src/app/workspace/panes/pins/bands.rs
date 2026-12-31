//! A tab's tree as the pins see it: each pin's band, with the tab's own panes sharing it, and
//! what is outside them all.

use crate::app::workspace::layout::Node;
use crate::app::workspace::panes::pins::{Pin, Pins, axis_of, inner_child};
use crate::pane::{Direction, PaneId};

/// A tab's tree taken apart.
pub(super) struct Parts {
    /// The tab's own panes outside the bands, if it has any there.
    pub(super) outside: Option<Node>,
    /// Each pin's band, in the pins' order: the pin, and the tab's own panes sharing it.
    pub(super) bands: Vec<Node>,
}

impl Pins {
    /// Take `root` apart. A pin it lacks, or that isn't in a band along its side, has one to
    /// itself; the panes around it there are outside.
    pub(super) fn parts(&self, root: &Node) -> Parts {
        let mut outside = Some(root.clone());
        let mut bands = Vec::with_capacity(self.0.len());
        for pin in &self.0 {
            let (band, rest) = match outside {
                Some(tree) => self.take_band(*pin, tree),
                None => (None, None),
            };
            bands.push(band.unwrap_or(Node::Leaf(pin.pane)));
            outside = rest;
        }
        Parts { outside, bands }
    }

    /// The band of `pin`, the outermost in `tree`, and the rest of it.
    fn take_band(&self, pin: Pin, tree: Node) -> (Option<Node>, Option<Node>) {
        if !tree.contains(pin.pane) {
            return (None, Some(tree));
        }
        if self.is_band(pin, &tree) {
            return (Some(tree), None);
        }
        match tree {
            Node::Split { axis, a, b, .. } if axis == axis_of(pin.side) && self.is_band(pin, if inner_child(pin.side) { &a } else { &b }) => {
                let (band, rest) = if inner_child(pin.side) { (a, b) } else { (b, a) };
                (Some(*band), Some(*rest))
            }
            tree => (None, tree.without(&|p| p == pin.pane)),
        }
    }

    /// Whether `tree` can be the band of `pin`: it holds `pin` once and no other, and
    /// `pin` reaches across all of it, sharing only its length.
    fn is_band(&self, pin: Pin, tree: &Node) -> bool {
        fn across(tree: &Node, pin: Pin) -> bool {
            match tree {
                Node::Leaf(id) => *id == pin.pane,
                Node::Split { axis, a, b, .. } => *axis != axis_of(pin.side) && (across(a, pin) || across(b, pin)),
            }
        }
        across(tree, pin) && tree.iter().filter(|&p| self.contains(p)).count() == 1
    }

    /// The tree of `parts`: the bands in their places around what is outside them.
    pub(super) fn join(&self, parts: Parts) -> Option<Node> {
        let mut bands: Vec<Node> = parts.bands;
        let mut tree = parts.outside.or_else(|| bands.pop())?;
        for (i, band) in bands.into_iter().enumerate().rev() {
            tree.wrap_edge(band, self.0[i].side, self.frac(i));
        }
        Some(tree)
    }

    /// How much of the space left by the pins outside it pin `i` takes.
    fn frac(&self, i: usize) -> f32 {
        self.shares()[i] / self.left_by(i, axis_of(self.0[i].side))
    }

    /// The tab's own panes outside the bands, if `root` has any there.
    pub(in crate::app) fn outside(&self, root: &Node) -> Option<Node> {
        self.parts(root).outside
    }

    /// Whether, in the tab with tree `root`, some of its own panes share a pin's band.
    pub(in crate::app) fn shared(&self, root: &Node) -> bool {
        self.parts(root).bands.iter().any(|b| b.len() > 1)
    }

    /// Take the pins out of `root`, from a session saved without their places, if it has
    /// nothing outside the bands: it had them on other sides then.
    pub(in crate::app) fn unfill(&self, root: &mut Node) {
        if self.outside(root).is_none()
            && let Some(own) = self.own(root)
        {
            *root = own;
        }
    }

    /// Put every pin in its place in `root`, adding those it lacks.
    pub(in crate::app) fn lay(&self, root: &mut Node) {
        self.relay(self, root);
    }

    /// Lay `root` out around these pins, where it was around `old`. A pin still on its side
    /// keeps the panes sharing its band. Those of any other join the panes outside the bands,
    /// from where they are, with the pin itself if it isn't one any more.
    pub(in crate::app) fn relay(&self, old: &Pins, root: &mut Node) {
        let Parts { mut outside, bands } = old.parts(root);
        let mut kept: Vec<Node> = Vec::new();
        for (i, band) in bands.into_iter().enumerate().rev() {
            let Pin { pane, side, .. } = old.0[i];
            if self.place(pane).is_some_and(|(now, _)| now == side) {
                kept.extend(band.without(&|p| p != pane && self.contains(p)));
            } else if let Some(left) = band.without(&|p| self.contains(p)) {
                match &mut outside {
                    Some(tree) => tree.wrap_edge(left, side, old.frac(i)),
                    None => outside = Some(left),
                }
            }
        }
        let outside = outside.and_then(|tree| tree.without(&|p| self.contains(p)));
        let band_of = |pin: &Pin| kept.iter().find(|b| b.contains(pin.pane)).cloned().unwrap_or(Node::Leaf(pin.pane));
        let bands = self.0.iter().map(band_of).collect();
        if let Some(tree) = self.join(Parts { outside, bands }) {
            *root = tree;
        }
    }

    /// Give the panes outside the bands of the tab with tree `root` equal shares of what the
    /// pins leave, and those in a band equal shares of it.
    pub(in crate::app) fn equalize(&self, root: &mut Node) {
        let mut parts = self.parts(root);
        parts.outside.iter_mut().chain(&mut parts.bands).for_each(Node::equalize);
        if let Some(tree) = self.join(parts) {
            *root = tree;
        }
    }

    /// Add `new` to `root` in the space the bands leave, when nothing else is there.
    pub(super) fn fill(&self, root: &mut Node, new: PaneId) {
        let bands = self.parts(root).bands;
        if let Some(tree) = self.join(Parts { outside: Some(Node::Leaf(new)), bands }) {
            *root = tree;
        }
    }
}

/// Exchange pin `pin` with pane `other` along the band both are in. Where `other` is one of
/// several side by side across the band, they all trade places with the pin, which reaches
/// across it.
pub(super) fn trade(band: &mut Node, pin: PaneId, other: PaneId, side: Direction) {
    let Node::Split { a, b, .. } = band else { return };
    let (with_pin, with_other) = if a.contains(pin) { (a, b) } else { (b, a) };
    if with_pin.contains(other) {
        return trade(with_pin, pin, other, side);
    }
    let moved = std::mem::replace(row(with_other, other, side), Node::Leaf(pin));
    if let Some(leaf) = find(with_pin, pin) {
        *leaf = moved;
    }
}

/// The part of a band along `side` with `pane` in it that reaches across the band.
pub(super) fn row(band: &mut Node, pane: PaneId, side: Direction) -> &mut Node {
    match band {
        Node::Split { axis, .. } if *axis == axis_of(side) => band,
        Node::Leaf(_) => band,
        Node::Split { a, b, .. } => row(if a.contains(pane) { a } else { b }, pane, side),
    }
}

/// The leaf of `pane` in `tree`.
fn find(tree: &mut Node, pane: PaneId) -> Option<&mut Node> {
    match tree {
        Node::Leaf(id) if *id == pane => Some(tree),
        Node::Leaf(_) => None,
        Node::Split { a, b, .. } => find(a, pane).or_else(|| find(b, pane)),
    }
}
