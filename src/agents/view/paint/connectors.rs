//! The tree connectors as they move. [`team_connectors`] takes the connector slots of a
//! layout (`layout::branch_slots`) once per layout and ties each piece to the row it is in,
//! grouping the pieces that meet end to end down one column into chains. Each frame,
//! [`place`] moves every piece with its row (that row's animated y and opacity, as the rows
//! are drawn) and fits each chain's pieces end to end again, so a line lengthens as a
//! team's members slide out from under its top row and shortens as they slide back, joined
//! at every frame: no gaps between pieces, none drawn twice (the ink is translucent), nothing
//! past the last child's elbow, and nothing above where the line leaves its parent. At rest
//! the marks are the layout's slots exactly.

use egui::{Color32, Painter, Rect, Vec2};

use crate::agents::model::AgentKey;
use crate::agents::view::layout::Layout;
use crate::agents::view::rows::Rows;
use crate::ui::icons;

/// The connectors' color: plain on a card's glass as on its surface, at every level.
pub(in crate::agents::view) const BRANCH_INK: Color32 = Color32::from_rgba_premultiplied(120, 120, 120, 120);

/// Draws a team's connector `marks` (see `connectors::place`), shifted by `offset` (content
/// to screen), each as opaque as its row, in [`BRANCH_INK`].
pub(in crate::agents::view) fn connector_marks(p: &Painter, marks: &[Mark], offset: Vec2) {
    for m in marks {
        match *m {
            Mark::Run { x, top, bottom, opacity } if opacity > 0.0 && bottom > top => {
                icons::icon_branch_run(p, x + offset.x, top + offset.y, bottom + offset.y, BRANCH_INK.gamma_multiply(opacity));
            }
            Mark::Elbow { slot, last, top, bottom, opacity } if opacity > 0.0 => {
                let ink = BRANCH_INK.gamma_multiply(opacity);
                icons::icon_branch_part(p, slot.translate(offset), ink, last, top + offset.y, bottom + offset.y);
            }
            _ => {}
        }
    }
}

/// One connector slot of a layout and the row it moves with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::agents::view) struct Piece {
    /// The slot as laid out (content coordinates): a zero-width run of plain line, or a
    /// row's elbow (see `icons::icon_branch_part`).
    pub(in crate::agents::view) slot: Rect,
    /// An elbow that ends its line (an L); `false` for a run.
    pub(in crate::agents::view) last: bool,
    /// The row it is in (the one its middle is in), and that row's top as laid out.
    pub(in crate::agents::view) owner: AgentKey,
    pub(in crate::agents::view) owner_top: f32,
}

impl Piece {
    /// Whether it is an elbow (a slot with width), not a plain run.
    pub(in crate::agents::view) fn is_elbow(&self) -> bool {
        self.slot.width() > 0.0
    }

    /// Where its line ends at the bottom as laid out: an L's at its arm (the slot's middle),
    /// anything else's at the slot's bottom.
    pub(in crate::agents::view) fn line_bottom(&self) -> f32 {
        if self.is_elbow() && self.last { self.slot.center().y } else { self.slot.bottom() }
    }
}

/// One team's connectors.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::agents::view) struct Connectors {
    /// The pieces that meet end to end down one column as laid out (each next one's top
    /// within 0.01 of the line bottom before it), top to bottom; a chain for each such line.
    pub(in crate::agents::view) chains: Vec<Vec<Piece>>,
}

/// What [`place`] says to draw for a piece this frame, in content coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::agents::view) enum Mark {
    /// A plain stretch of line down `x` from `top` to `bottom`.
    Run { x: f32, top: f32, bottom: f32, opacity: f32 },
    /// A row's elbow: `slot` moved with its row, its own line drawn only from `top` to
    /// `bottom` (an L's line still stops where its curve starts; its `bottom` is its arm).
    Elbow { slot: Rect, last: bool, top: f32, bottom: f32, opacity: f32 },
}

/// Each open team's connectors in `layout` (made from `rows`), by its top row's key, in the
/// order of `rows.teams`; a team with no connector slots isn't listed.
pub(in crate::agents::view) fn team_connectors(rows: &Rows, layout: &Layout) -> Vec<(AgentKey, Connectors)> {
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

/// Where each of `c`'s chains starts (content coordinates) with its rows' tops at `y(owner)`
/// (`None` for a row that isn't drawn): nothing of it is drawn above that. `None` for a chain
/// none of whose rows are drawn.
pub(in crate::agents::view) fn line_starts(c: &Connectors, y: impl Fn(AgentKey) -> Option<f32>) -> Vec<Option<f32>> {
    // The line a chain goes on from, down its column: a line split round an avatar sitting
    // on it goes on as the next chain, from the same row, and never starts above the first.
    let mut above: Option<(f32, AgentKey, f32)> = None;
    let top = |p: &Piece| y(p.owner).map(|y| p.slot.top() + y - p.owner_top);
    c.chains
        .iter()
        .map(|chain| {
            let (first, end) = (chain.first()?, chain.last()?);
            // The line starts where its first piece (its parent's, as laid out) is drawn.
            let Some(mut lo) = top(first).or_else(|| chain.iter().filter_map(top).reduce(f32::min)) else {
                above = None;
                return None;
            };
            let x = first.slot.left();
            if let Some((ax, owner, alo)) = above
                && (ax - x).abs() < 0.01
                && owner == first.owner
            {
                lo = lo.max(alo);
            }
            above = Some((x, end.owner, lo));
            Some(lo)
        })
        .collect()
}

/// `c`'s marks this frame: `at(owner)` is where that row's top is drawn now (content
/// coordinates), how opaque it is, and whether it is going away; `None` when it isn't drawn.
/// `going`: the connectors themselves are going (their team closed, or has none now): then
/// only the lines whose last row goes too are drawn, a closing team's, and not lines whose
/// rows stay (moved under another team, or left by a top row that went) and have their own.
pub(in crate::agents::view) fn place(c: &Connectors, going: bool, at: impl Fn(AgentKey) -> Option<(f32, f32, bool)>) -> Vec<Mark> {
    let mut marks = Vec::new();
    let mut kept: Vec<Kept> = Vec::new();
    let starts = line_starts(c, |key| at(key).map(|(y, ..)| y));
    for (chain, lo) in c.chains.iter().zip(starts) {
        let (Some(first), Some(end), Some(lo)) = (chain.first(), chain.last(), lo) else { continue };
        kept.clear();
        for piece in chain {
            if let Some((y, opacity, _)) = at(piece.owner) {
                kept.push(Kept { piece: *piece, dy: y - piece.owner_top, opacity, line: opacity });
            }
        }
        // Without its last piece's row the line has no end to reach.
        match at(end.owner) {
            Some((_, _, ends_going)) if ends_going || !going => {}
            _ => continue,
        }
        place_chain(&mut kept, first.owner, lo, end.is_elbow() && end.last, &mut marks);
    }
    marks
}

/// A piece of a chain this frame: how far its row has moved from where it was laid out, how
/// opaque that row is, and how opaque the line is through it: as the most opaque piece
/// drawn below it (the line is there as long as a child below it shows), or its own for the
/// lowest.
struct Kept {
    piece: Piece,
    dy: f32,
    opacity: f32,
    line: f32,
}

impl Kept {
    fn top(&self) -> f32 {
        self.piece.slot.top() + self.dy
    }

    /// Its arm's height, drawn now.
    fn centre(&self) -> f32 {
        self.piece.slot.center().y + self.dy
    }
}

/// One chain's marks from `kept`, its pieces drawn now, the line starting at `lo` under
/// `parent` (the row its first piece is in). A line that
/// ends in an L (`to_arm`) ends at the lowest arm drawn, whichever row that is (a member
/// joining slides out from its top row, members trade places as they re-sort); another
/// ends at its lowest piece.
fn place_chain(kept: &mut [Kept], parent: AgentKey, lo: f32, to_arm: bool, marks: &mut Vec<Mark>) {
    let hi = if to_arm {
        kept.iter().filter(|k| k.piece.is_elbow()).map(Kept::centre).fold(f32::NEG_INFINITY, f32::max)
    } else {
        kept.iter().map(|k| k.piece.line_bottom() + k.dy).fold(f32::NEG_INFINITY, f32::max)
    };
    if hi <= lo {
        return;
    }
    // Down the line in the order the rows are drawn, not as laid out.
    kept.sort_by(|a, b| a.top().total_cmp(&b.top()));
    // The line through a piece is as opaque as the most opaque member drawn below it (not
    // the parent's own pieces: its line goes with its members).
    let mut below: Option<f32> = None;
    for k in kept.iter_mut().rev() {
        k.line = below.unwrap_or(k.opacity);
        if k.piece.owner != parent {
            below = Some(below.map_or(k.opacity, |b| b.max(k.opacity)));
        }
    }
    // Each piece's stretch is [j, next j]: it starts at its own top, but not before the
    // one above has reached its own arm, and never above the one before it.
    let mut j = lo;
    for (i, k) in kept.iter().enumerate() {
        let next = match kept.get(i + 1) {
            Some(n) => {
                let floor = if k.piece.is_elbow() { k.centre() } else { k.top() };
                n.top().max(floor).max(j).min(hi)
            }
            None => hi,
        };
        let centre = k.centre();
        if k.piece.is_elbow() && centre >= lo - 0.01 && centre <= hi + 0.01 {
            // The lowest arm drawn ends the line: an L. Any other is a ├ while it is above
            // it, even the one laid out as the L.
            let last = centre >= hi - 0.01;
            let slot = k.piece.slot.translate(egui::vec2(0.0, k.dy));
            if last || (k.line - k.opacity).abs() < 1e-3 {
                marks.push(Mark::Elbow { slot, last, top: j, bottom: next, opacity: k.opacity });
            } else {
                // A ├ fading in or out on a line that stays: the line through it stays too.
                marks.push(Mark::Elbow { slot, last, top: j, bottom: j, opacity: k.opacity });
                marks.push(Mark::Run { x: k.piece.slot.left(), top: j, bottom: next, opacity: k.line });
            }
        } else if next > j {
            marks.push(Mark::Run { x: k.piece.slot.left(), top: j, bottom: next, opacity: k.line });
        }
        j = next;
    }
}
