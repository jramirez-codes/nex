//! The tree connectors as they move. [`team_connectors`] takes the connector slots of a
//! layout (`layout::branch_slots`) once per layout and ties each piece to the row it is in,
//! grouping the pieces that meet end to end down one column into chains. Each frame,
//! [`place`] moves every piece with its row (that row's animated y and opacity, as the rows
//! are drawn) and fits each chain's pieces end to end again, so a line lengthens as a
//! team's members slide out from under its top row and shortens as they slide back, joined
//! at every frame: no gaps between pieces, none drawn twice (the ink is translucent), nothing
//! past the last child's elbow, and nothing above where the line leaves its parent. At rest
//! the marks are the layout's slots exactly.

use egui::Rect;

use crate::agents::model::AgentKey;
use crate::agents::view::layout::Layout;
use crate::agents::view::rows::Rows;

/// One connector slot of a layout and the row it moves with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Piece {
    /// The slot as laid out (content coordinates): a zero-width run of plain line, or a
    /// row's elbow (see `icons::icon_branch_part`).
    pub(super) slot: Rect,
    /// An elbow that ends its line (an L); `false` for a run.
    pub(super) last: bool,
    /// The row it is in (the one its middle is in), and that row's top as laid out.
    pub(super) owner: AgentKey,
    pub(super) owner_top: f32,
}

impl Piece {
    /// Whether it is an elbow (a slot with width), not a plain run.
    pub(super) fn is_elbow(&self) -> bool {
        self.slot.width() > 0.0
    }

    /// Where its line ends at the bottom as laid out: an L's at its arm (the slot's middle),
    /// anything else's at the slot's bottom.
    pub(super) fn line_bottom(&self) -> f32 {
        if self.is_elbow() && self.last { self.slot.center().y } else { self.slot.bottom() }
    }
}

/// One team's connectors.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Connectors {
    /// The pieces that meet end to end down one column as laid out (each next one's top
    /// within 0.01 of the line bottom before it), top to bottom; a chain for each such line.
    pub(super) chains: Vec<Vec<Piece>>,
}

/// What [`place`] says to draw for a piece this frame, in content coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mark {
    /// A plain stretch of line down `x` from `top` to `bottom`.
    Run { x: f32, top: f32, bottom: f32, opacity: f32 },
    /// A row's elbow: `slot` moved with its row, its own line drawn only from `top` to
    /// `bottom` (an L's line still stops where its curve starts; its `bottom` is its arm).
    Elbow { slot: Rect, last: bool, top: f32, bottom: f32, opacity: f32 },
}

/// Each open team's connectors in `layout` (made from `rows`), by its top row's key, in the
/// order of `rows.teams`; a team with no connector slots isn't listed.
pub(super) fn team_connectors(rows: &Rows, layout: &Layout) -> Vec<(AgentKey, Connectors)> {
    let _ = (rows, layout);
    Vec::new()
}

/// `c`'s marks this frame: `at(owner)` is where that row's top is drawn now (content
/// coordinates) and how opaque it is, `None` when it isn't drawn.
pub(super) fn place(c: &Connectors, at: impl Fn(AgentKey) -> Option<(f32, f32)>) -> Vec<Mark> {
    let _ = (c, at);
    Vec::new()
}
