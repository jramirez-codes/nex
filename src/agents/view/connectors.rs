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
    // Each slot belongs to the row its middle is in.
    let mut by_team: Vec<Vec<Piece>> = vec![Vec::new(); rows.teams.len()];
    for &(slot, last) in &layout.slots {
        let y = slot.center().y;
        let at = layout.rows.partition_point(|p| p.rect.bottom() <= y).min(layout.rows.len().saturating_sub(1));
        if let Some(p) = layout.rows.get(at) {
            let row = &rows.rows[p.row];
            by_team[row.team].push(Piece { slot, last, owner: row.key(), owner_top: p.rect.top() });
        }
    }
    let mut out = Vec::new();
    for (team, mut pieces) in by_team.into_iter().enumerate() {
        if pieces.is_empty() {
            continue;
        }
        pieces.sort_by(|a, b| a.slot.left().total_cmp(&b.slot.left()).then(a.slot.top().total_cmp(&b.slot.top())));
        out.push((rows.teams[team].key, Connectors { chains: chains_of(pieces) }));
    }
    out
}

/// `pieces` (sorted by column, then top) split into the lines that meet end to end.
fn chains_of(pieces: Vec<Piece>) -> Vec<Vec<Piece>> {
    let mut chains: Vec<Vec<Piece>> = Vec::new();
    for piece in pieces {
        let joins = chains
            .last()
            .and_then(|c| c.last())
            .is_some_and(|prev| (prev.slot.left() - piece.slot.left()).abs() < 0.01 && piece.slot.top() <= prev.line_bottom() + 0.01);
        match chains.last_mut() {
            Some(chain) if joins => chain.push(piece),
            _ => chains.push(vec![piece]),
        }
    }
    chains
}

/// `c`'s marks this frame: `at(owner)` is where that row's top is drawn now (content
/// coordinates) and how opaque it is, `None` when it isn't drawn.
pub(super) fn place(c: &Connectors, at: impl Fn(AgentKey) -> Option<(f32, f32)>) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut kept: Vec<(Piece, f32, f32)> = Vec::new();
    for chain in &c.chains {
        // Without its last piece's row the line has no end to reach.
        let Some(end) = chain.last() else { continue };
        if at(end.owner).is_none() {
            continue;
        }
        kept.clear();
        for piece in chain {
            if let Some((y, opacity)) = at(piece.owner) {
                kept.push((*piece, y - piece.owner_top, opacity));
            }
        }
        place_chain(&kept, &mut marks);
    }
    marks
}

/// One chain's marks, from its kept pieces and their shifts and opacities.
fn place_chain(kept: &[(Piece, f32, f32)], marks: &mut Vec<Mark>) {
    let (Some(first), Some(last)) = (kept.first(), kept.last()) else { return };
    let lo = first.0.slot.top() + first.1;
    let hi = last.0.line_bottom() + last.1;
    if hi <= lo {
        return;
    }
    // Each piece's stretch is [j, next j]: it starts at its own top, but not before the
    // one above has reached its own arm, and never above the one before it.
    let mut j = lo;
    for (k, &(piece, dy, opacity)) in kept.iter().enumerate() {
        let next = match kept.get(k + 1) {
            Some(&(n, ndy, _)) => {
                let floor = if piece.is_elbow() { piece.slot.center().y + dy } else { piece.slot.top() + dy };
                let start = (n.slot.top() + ndy).max(floor).max(j);
                if start < hi { start } else { hi }
            }
            None => hi,
        };
        let centre = piece.slot.center().y + dy;
        if piece.is_elbow() && centre >= lo - 0.01 && centre <= hi + 0.01 {
            marks.push(Mark::Elbow { slot: piece.slot.translate(egui::vec2(0.0, dy)), last: piece.last, top: j, bottom: next, opacity });
        } else if next > j {
            marks.push(Mark::Run { x: piece.slot.left(), top: j, bottom: next, opacity });
        }
        j = next;
    }
}
