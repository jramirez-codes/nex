//! Where things go on the Agents pane, without drawing them: the sections and the grid of
//! cards (`layout`), a team card's height and its inset list's rows, the status pill and
//! its chevron, the closed card's strip of capsules (`capsule_layout`), and how far in a
//! helper row and its tree connectors sit. Pure geometry, so the tests check it directly.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Pos2, Rect, Vec2};

use crate::agents::group::{Branch, Group, Member, Step, same_step};
use crate::agents::model::Status;
use crate::agents::view::{
    CARD_H, GAP, INDENT_STEP, LIST_INSET, MAX_COLUMNS, MIN_CARD_W, MORE_H, MORE_W, ROW_H, ROWS_SHOWN, SECTION_H, SIDE, STRIP_H, TITLE_Y, WIDE_LIST,
};
use crate::layout::PaneId;

/// How tall a team's card is, open (`Some(show all)`) or closed.
pub(super) fn team_height(g: &Group, open: Option<bool>) -> f32 {
    match open {
        None => CARD_H + STRIP_H,
        Some(all) => {
            let n = g.members.len();
            let shown = if all { n } else { n.min(ROWS_SHOWN) };
            let more = if n > ROWS_SHOWN { MORE_H } else { 0.0 };
            CARD_H + 2.0 + shown as f32 * ROW_H + more + LIST_INSET
        }
    }
}

/// The rows an open team's list shows (all of them, or the first few).
pub(super) fn shown_members(g: &Group, all: bool) -> &[Member] {
    if all { &g.members } else { &g.members[..g.members.len().min(ROWS_SHOWN)] }
}

/// The inset list inside an open team card `r`.
pub(super) fn list_rect(r: Rect) -> Rect {
    Rect::from_min_max(Pos2::new(r.left() + LIST_INSET, r.top() + CARD_H + 2.0), Pos2::new(r.right() - LIST_INSET, r.bottom() - LIST_INSET))
}

/// Helper row `i` of the list in card `r`.
pub(super) fn row_rect(r: Rect, i: usize) -> Rect {
    let list = list_rect(r);
    Rect::from_min_size(Pos2::new(list.left(), list.top() + i as f32 * ROW_H), Vec2::new(list.width(), ROW_H))
}

/// Where the sections and cards go, in content coordinates (before scrolling). `T`: the
/// teams laid out (a shared [`Group`], or the view's card made from one).
pub(super) struct Layout<T> {
    /// Each status with cards: its count and its header's rect.
    pub(super) sections: Vec<(Status, usize, Rect)>,
    pub(super) cards: Vec<(Arc<T>, Rect)>,
    pub(super) content_h: f32,
}

/// Lay `teams` (sorted by status, as [`groups`](crate::agents::group::groups) leaves them) out `width` wide: a header per status, then its cards in as many columns as
/// fit. A closed team is a cell of the grid like any card, only taller, so teams fill rows
/// of their own first and the single cards follow (no row mixes heights); an open team
/// spans the row, as tall as its list.
pub(super) fn layout<T: AsRef<Group>>(teams: &[Arc<T>], width: f32, expanded: &HashMap<PaneId, bool>) -> Layout<T> {
    let columns = (((width + GAP) / (MIN_CARD_W + GAP)).floor() as usize).clamp(1, MAX_COLUMNS);
    let card_w = (width - GAP * (columns as f32 - 1.0)) / columns as f32;
    let mut sections: Vec<(Status, usize, Rect)> = Vec::new();
    let mut cards: Vec<(Arc<T>, Rect)> = Vec::with_capacity(teams.len());
    let mut y = 4.0;
    let mut rest = teams;
    for status in Status::ALL {
        // Sorted by status: this one's teams are the next ones.
        let (group, after) = rest.split_at(rest.iter().take_while(|t| group_of(t).lead.status == status).count());
        rest = after;
        if group.is_empty() {
            continue;
        }
        sections.push((status, group.len(), Rect::from_min_size(Pos2::new(SIDE, y), Vec2::new(width, SECTION_H))));
        y += SECTION_H;
        // The row being filled: how many cards it has, and how tall they are.
        let mut col = 0;
        let mut row_h = 0.0;
        let is_team = |t: &&Arc<T>| group_of(t).is_team();
        for t in group.iter().filter(is_team).chain(group.iter().filter(|t| !is_team(t))) {
            let g = group_of(t);
            let open = g.is_team().then(|| expanded.get(&g.key()).copied()).flatten();
            let h = if g.is_team() { team_height(g, open) } else { CARD_H };
            if col > 0 && (open.is_some() || h != row_h) {
                y += row_h + GAP;
                col = 0;
            }
            if open.is_some() {
                cards.push((Arc::clone(t), Rect::from_min_size(Pos2::new(SIDE, y), Vec2::new(width, h))));
                y += h + GAP;
                continue;
            }
            cards.push((Arc::clone(t), Rect::from_min_size(Pos2::new(SIDE + col as f32 * (card_w + GAP), y), Vec2::new(card_w, h))));
            row_h = h;
            col += 1;
            if col == columns {
                y += row_h + GAP;
                col = 0;
            }
        }
        if col > 0 {
            y += row_h + GAP;
        }
        y += 6.0;
    }
    Layout { sections, cards, content_h: y + 12.0 }
}

/// The team a laid-out item is.
fn group_of<T: AsRef<Group>>(t: &Arc<T>) -> &Group {
    (**t).as_ref()
}

/// The status pill in header `r`, for a label `label_w` wide: top right.
pub(super) fn pill_rect(r: Rect, label_w: f32) -> Rect {
    Rect::from_min_size(Pos2::new(r.right() - 16.0 - (label_w + 26.0), r.top() + TITLE_Y - 10.0), Vec2::new(label_w + 26.0, 20.0))
}

/// Where a team's chevron is drawn: just left of its status `pill`.
pub(super) fn chevron_center(pill: Rect) -> Pos2 {
    Pos2::new(pill.left() - 16.0, pill.center().y)
}

/// The chevron's click box: a finger-sized square around it, not past the pill.
pub(super) fn chevron_hit(pill: Rect) -> Rect {
    let at = chevron_center(pill);
    Rect::from_min_max(Pos2::new(at.x - 16.0, at.y - 16.0), Pos2::new(pill.left() - 2.0, at.y + 16.0))
}

/// Where a closed team's strip puts its steps, from the strip's left edge.
#[derive(Debug, PartialEq)]
pub(super) struct CapsuleLayout {
    /// The left edge of each step that fits (the first so many of them).
    pub(super) xs: Vec<f32>,
    /// The hairlines joining a pipeline's stage to the one before: from and to.
    pub(super) joins: Vec<(f32, f32)>,
    /// The `+N` capsule's left edge and its N: the agents that don't fit.
    pub(super) more: Option<(f32, usize)>,
}

/// Lay `steps`, each `widths` wide, along a strip `strip_w` wide: a pipeline's stages joined
/// by a hairline to the stage before, side by side with another of the same stage (`build`,
/// `build-2`), a nested pipeline's name before its stages. `+N` for what doesn't fit.
pub(super) fn capsule_layout(steps: &[Step], widths: &[f32], strip_w: f32) -> CapsuleLayout {
    // The agents from step `i` on (what a `+N` there stands for).
    let left = |i: usize| steps[i..].iter().filter(|s| s.agent().is_some()).count();
    let mut laid = CapsuleLayout { xs: Vec::new(), joins: Vec::new(), more: None };
    let mut x = 0.0;
    let mut prev: Option<&Step> = None;
    for (i, (step, &w)) in steps.iter().zip(widths).enumerate() {
        let (gap, joined) = match (prev, step) {
            (None, _) => (0.0, false),
            (_, Step::Heading(_)) => (14.0, false),
            (Some(Step::Heading(_)), _) => (8.0, false),
            (Some(Step::Stage(a)), Step::Stage(b)) if !same_step(a, b) => (16.0, true),
            _ => (6.0, false),
        };
        let room = strip_w - x - gap - if left(i + 1) > 0 { MORE_W + 6.0 } else { 0.0 };
        if w > room {
            laid.more = Some((x + if prev.is_some() { 6.0 } else { 0.0 }, left(i)));
            break;
        }
        if joined {
            laid.joins.push((x + 3.0, x + gap - 3.0));
        }
        x += gap;
        laid.xs.push(x);
        x += w;
        prev = Some(step);
    }
    laid
}

/// Where a helper row's text starts, for a row whose left edge is `left`: after its tile,
/// `level` steps in ([`row_level`]).
pub(super) fn row_text_x(left: f32, level: usize) -> f32 {
    left + 12.0 + row_indent(level) + 26.0 + 10.0
}

/// How far a row `level` steps in has its tile in: a step a level, so a child's tile starts
/// a little right of its parent's centre, room for the connector's arm.
pub(super) fn row_indent(level: usize) -> f32 {
    INDENT_STEP * level as f32
}

/// How many levels a list `list_w` wide indents before deeper rows line up with the
/// deepest: five where there's room, three in a phone-narrow card.
pub(super) fn indent_cap(list_w: f32) -> usize {
    if list_w >= WIDE_LIST { 5 } else { 3 }
}

/// How many steps in a row sits, its [`Branch::level`] up to `cap` steps.
pub(super) fn row_level(b: &Branch, cap: usize) -> usize {
    b.level.min(cap)
}

/// Where the connectors in a list `list` go (its first `shown` rows; `branches` are its
/// [`Group::branches`], worked out once per list), as [`icons::icon_branch`](crate::ui::icons::icon_branch)
/// slots (`true`: it ends there, an L) and zero-width runs of plain line. A connected row
/// has its own ├ or └, from the column one step left of its tile to just short of its tile.
/// Each parent's line comes down that column: from just under its tile (from its row's
/// middle when the cap has it beside the column, or from its first child's row for the
/// card's lead) to its last connected child, running through the rows between, around a
/// tile that sits on it (a pipeline at its agent's level). Lines that meet in one column
/// merge. By slot, so they stay while rows glide.
pub(super) fn branch_slots(list: Rect, branches: &[Branch], shown: usize) -> Vec<(Rect, bool)> {
    let cap = indent_cap(list.width());
    // The line for the children of a row `level` steps in comes down its tile's centre.
    let column = |level: usize| list.left() + 12.0 + row_indent(level) + 13.0;
    let slot_top = |i: usize| list.top() + i as f32 * ROW_H;
    let shown = shown.min(branches.len());
    let level = |i: usize| row_level(&branches[i], cap);
    // Per row: the columns lines run through it in, and the one a line leaves it down by.
    let mut through: Vec<Vec<usize>> = vec![Vec::new(); shown];
    let mut lead_in: Vec<Option<usize>> = vec![None; shown];
    let mut parents: Vec<Option<usize>> = branches.iter().filter(|b| b.linked).map(|b| b.parent).collect();
    parents.sort();
    parents.dedup();
    for p in parents {
        let kids: Vec<usize> = (0..branches.len()).filter(|&i| branches[i].linked && branches[i].parent == p).collect();
        let (Some(&first), Some(&last)) = (kids.first(), kids.last()) else { continue };
        let col = level(first) - 1;
        let start = match p {
            None => first,
            Some(j) => {
                if first < shown {
                    lead_in[j] = Some(col);
                }
                j + 1
            }
        };
        for r in (start..=last).take_while(|&r| r < shown).filter(|r| !kids.contains(r)) {
            through[r].push(col);
        }
    }
    let mut out = Vec::new();
    for (i, b) in branches.iter().enumerate().take(shown) {
        let (top, bottom) = (slot_top(i), slot_top(i + 1));
        let mid = top + ROW_H / 2.0;
        let own = b.linked.then(|| level(i) - 1);
        let mut last = b.last;
        let mut cols = std::mem::take(&mut through[i]);
        cols.sort_unstable();
        cols.dedup();
        // A line through its own column makes its connector a ├.
        if let Some(c) = own
            && let Some(k) = cols.iter().position(|&x| x == c)
        {
            cols.remove(k);
            last = false;
        }
        for &c in &cols {
            let x = column(c);
            if c == level(i) {
                // Its tile is on the line: around it.
                out.push((Rect::from_min_max(Pos2::new(x, top), Pos2::new(x, mid - 13.0 - 3.0)), false));
                out.push((Rect::from_min_max(Pos2::new(x, mid + 13.0 + 3.0), Pos2::new(x, bottom)), false));
            } else {
                out.push((Rect::from_min_max(Pos2::new(x, top), Pos2::new(x, bottom)), false));
            }
        }
        if let Some(c) = own {
            out.push((Rect::from_min_max(Pos2::new(column(c), top), Pos2::new(list.left() + 12.0 + row_indent(level(i)) - 3.0, bottom)), last));
        }
        match lead_in[i] {
            // Capped beside its children: its own connector carries the line on.
            Some(c) if Some(c) == own => {
                if let Some(slot) = out.last_mut() {
                    slot.1 = false;
                }
            }
            Some(c) if !cols.contains(&c) => {
                let from = if c == level(i) { mid + 13.0 + 3.0 } else { mid };
                out.push((Rect::from_min_max(Pos2::new(column(c), from), Pos2::new(column(c), bottom)), false));
            }
            _ => {}
        }
    }
    out
}
