//! Where things go on the Agents pane, without drawing them: the section headers, each
//! shown row (a closed team shows only its top row), each team's card, and the tree
//! connectors (`branch_slots`). Pure geometry, so the tests check it directly.
//!
//! A section is a header, then its teams' cards, [`CARD_GAP`] apart: each team's top row,
//! and its members after it, inside the card, while the team is open, then a local agent's
//! Notes row (always) and, while that is open, its notes and `+ New note`. Cards sit `side` in
//! from the body's edges and the list starts at the body's top: the first header's room above
//! its title is the same gap as above any other section's, and its height keeps the first
//! card's border (stroked inside it, and the glow round one on screen) clear of the pane's
//! edge; an avatar sits
//! `pad + level × step` in, so a member's connector has room for its arm.
//!
//! Coordinates are the list's content coordinates: x from 0 at the body's left edge, y from
//! 0 at its top, before scrolling.

use std::collections::HashSet;

use egui::{Pos2, Rect, Vec2};

use crate::agents::model::AgentKey;
use crate::agents::view::rows::{Row, RowKind, Rows, Section};

/// Narrower than this, the list is the phone's: bigger type, tighter levels.
pub(super) const NARROW_W: f32 = 520.0;

/// Between two cards.
pub(super) const CARD_GAP: f32 = 10.0;

/// How much further in each level past [`Metrics::cap`] sits, for the Notes group's rows: a
/// folder's depth always shows. Wide enough that a connector still comes down from the middle
/// of the tile above.
const DEEP_STEP: f32 = 17.0;

/// Where a top row's avatar is centred, from the row's top: on its middle line, as main's
/// cards had it, so its top lines up with the card's top line whatever is under it (a step
/// bar).
fn top_avatar_y(m: &Metrics) -> f32 {
    m.agent_h / 2.0
}

/// How many lines of text `row` draws (see `paint::row`): an agent's title (two when it's
/// `long` with nothing for line 2), its task, its meta line; a member's name with its task
/// beside it (wide) or under it (narrow), then its meta line. Not a pipeline's.
pub(super) fn text_lines(row: &Row, m: &Metrics, long: bool) -> usize {
    let task = row.task.is_some() as usize;
    match row.kind {
        RowKind::Agent => 1 + task.max(long as usize) + 1,
        RowKind::Sub | RowKind::NotesGroup | RowKind::NoteFolder | RowKind::Note | RowKind::NewNote if m.narrow => 1 + task + 1,
        RowKind::Sub | RowKind::NotesGroup | RowKind::NoteFolder | RowKind::Note | RowKind::NewNote => 2,
        RowKind::Pipeline => 2,
    }
}

/// Where a row of `kind`, `h` tall, has its lines' centres (from its top): stacked
/// [`Metrics::pitch`] apart, the block centred on the row (and so on its tile).
pub(super) fn line_ys(kind: RowKind, m: &Metrics, h: f32) -> Vec<f32> {
    let pad = if kind == RowKind::Agent { m.agent_pad } else { m.sub_pad };
    let n = ((h - 2.0 * pad) / m.pitch).round().max(1.0) as usize;
    (0..n).map(|i| h / 2.0 + m.pitch * (i as f32 - (n as f32 - 1.0) / 2.0)).collect()
}

/// The sizes of one layout, wide (desktop) or narrow (phone). See [`Metrics::for_width`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Metrics {
    /// The phone's: bigger type, tighter levels.
    pub(super) narrow: bool,
    /// From the body's edge to a row's edge (wide: the highlight's inset; narrow: the
    /// group's).
    pub(super) side: f32,
    /// Inside a row, from its left edge to a top-level avatar.
    pub(super) pad: f32,
    /// How much further in each level of a team's tree sits.
    pub(super) step: f32,
    /// Levels indented before deeper rows line up with the deepest.
    pub(super) cap: usize,
    /// A top row's avatar, and a sub row's.
    pub(super) avatar: f32,
    pub(super) sub_avatar: f32,
    /// From an avatar's right edge to its row's text.
    pub(super) gap: f32,
    /// Row heights: a pipeline's, a standalone agent's, a team member's.
    pub(super) pipeline_h: f32,
    pub(super) agent_h: f32,
    /// A top agent row with nothing for line 2 (no task, a title that fits on line 1): its
    /// name and its meta line.
    pub(super) agent_short_h: f32,
    pub(super) sub_h: f32,
    /// From one line of a card's or member's text to the next, the same at every width.
    pub(super) pitch: f32,
    /// Above and below an agent card's lines, and a member row's.
    pub(super) agent_pad: f32,
    pub(super) sub_pad: f32,
    /// A section header's height.
    pub(super) section_h: f32,
    /// Font sizes: line 1 (name, age), line 2 (task), line 3 (meta), section headers.
    pub(super) font1: f32,
    pub(super) font2: f32,
    pub(super) font3: f32,
    pub(super) font_section: f32,
}

impl Metrics {
    /// The desktop's, from main's cards: 74 pt agent cards 18 pt in, 40 pt tiles 14 pt in,
    /// 14 pt bold names, 36 pt steps, five levels.
    pub(super) const WIDE: Metrics = Metrics {
        narrow: false,
        side: 18.0,
        pad: 14.0,
        step: 36.0,
        cap: 5,
        avatar: 40.0,
        sub_avatar: 26.0,
        gap: 13.0,
        pipeline_h: 84.0,
        agent_h: 74.0,
        agent_short_h: 56.0,
        sub_h: 46.0,
        pitch: 18.0,
        agent_pad: 10.0,
        sub_pad: 5.0,
        section_h: 40.0,
        font1: 14.0,
        font2: 13.0,
        font3: 12.0,
        font_section: 14.0,
    };

    /// The phone's: 15 pt rows, 32 pt steps, three levels.
    pub(super) const NARROW: Metrics = Metrics {
        narrow: true,
        side: 14.0,
        pad: 12.0,
        step: 32.0,
        cap: 3,
        avatar: 40.0,
        sub_avatar: 26.0,
        gap: 12.0,
        // The same vertical rhythm as wide: only the room across and the type change.
        pipeline_h: 84.0,
        agent_h: 74.0,
        agent_short_h: 56.0,
        sub_h: 46.0,
        pitch: 18.0,
        agent_pad: 10.0,
        sub_pad: 5.0,
        section_h: 40.0,
        font1: 15.0,
        font2: 14.0,
        font3: 12.5,
        font_section: 15.0,
    };

    /// [`Metrics::NARROW`] for a body narrower than [`NARROW_W`], else [`Metrics::WIDE`].
    pub(super) fn for_width(width: f32) -> Metrics {
        if width < NARROW_W { Metrics::NARROW } else { Metrics::WIDE }
    }
}

/// One row where it goes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    /// The row, by index in [`Rows::rows`].
    pub(super) row: usize,
    /// The whole row: its highlight's rect, and its click target.
    pub(super) rect: Rect,
    /// Its level, capped at [`Metrics::cap`].
    pub(super) level: usize,
    /// Its avatar: [`Metrics::avatar`] square for a top row, [`Metrics::sub_avatar`] for a
    /// member, `pad + level × step` in from the row's left edge, centred on the row.
    pub(super) avatar: Rect,
    /// Where its text starts: the avatar's right edge plus [`Metrics::gap`].
    pub(super) text_x: f32,
    /// It's its card's last row: its highlight keeps off the card's bottom edge as off its
    /// sides (see `paint::member_rect`).
    pub(super) last: bool,
}

/// Where everything goes (see the module docs).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Layout {
    pub(super) metrics: Metrics,
    /// Each section's header.
    pub(super) headers: Vec<(Section, Rect)>,
    /// Each team's card (around its top row and, while it's open, its members), by the
    /// team's key.
    pub(super) cards: Vec<(AgentKey, Rect)>,
    /// The rows shown, in reading order: every team's top row, and an open team's members
    /// after it.
    pub(super) rows: Vec<Placed>,
    /// The tree connectors of the open teams ([`branch_slots`]).
    pub(super) slots: Vec<(Rect, bool)>,
    pub(super) content_h: f32,
}

/// How tall `row` is: by its kind, a top agent row short when it has nothing for line 2
/// (no task, and a title that isn't `long`: too long for line 1, so running on into line 2).
pub(super) fn row_height(row: &Row, m: &Metrics, long: bool) -> f32 {
    match row.kind {
        RowKind::Pipeline => m.pipeline_h,
        RowKind::Agent => 2.0 * m.agent_pad + text_lines(row, m, long) as f32 * m.pitch,
        RowKind::Sub | RowKind::NotesGroup | RowKind::NoteFolder | RowKind::Note | RowKind::NewNote => {
            2.0 * m.sub_pad + text_lines(row, m, long) as f32 * m.pitch
        }
    }
}

/// Lay `rows` out `width` wide (the body's width), with the teams in `open` open, every
/// title fitting on line 1.
#[cfg(test)]
pub(super) fn layout(rows: &Rows, width: f32, open: &HashSet<AgentKey>) -> Layout {
    layout_titled(rows, width, open, &HashSet::new())
}

/// As [`layout`], the top rows in `long` with a title too long for line 1 (see
/// [`row_height`]).
pub(super) fn layout_titled(rows: &Rows, width: f32, open: &HashSet<AgentKey>, long: &HashSet<AgentKey>) -> Layout {
    let m = Metrics::for_width(width);
    let row_w = width - 2.0 * m.side;
    let mut y = 0.0;
    let mut headers = Vec::with_capacity(rows.sections.len());
    let mut cards = Vec::new();
    let mut placed: Vec<Placed> = Vec::new();
    for (section, teams) in &rows.sections {
        headers.push((*section, Rect::from_min_size(Pos2::new(m.side, y), Vec2::new(row_w, m.section_h))));
        y += m.section_h;
        for (n, team) in rows.teams[teams.clone()].iter().enumerate() {
            if n > 0 {
                y += CARD_GAP;
            }
            let top = y;
            // The top row, and while the card is open its members, its Notes row, and its
            // notes while that is open.
            let card_open = team.opens() && open.contains(&team.key);
            let members = if card_open { team.members() } else { 0..0 };
            let notes_open = rows.rows.get(team.notes).filter(|r| r.kind == RowKind::NotesGroup).is_some_and(|r| open.contains(&r.key()));
            let notes = if !card_open {
                0..0
            } else if notes_open {
                team.notes..team.rows.end
            } else {
                team.notes..(team.notes + 1).min(team.rows.end)
            };
            let before = placed.len();
            // Rows inside a closed folder, at any depth: parents come before children.
            let mut hidden = HashSet::new();
            for i in std::iter::once(team.rows.start).chain(members).chain(notes) {
                let row = &rows.rows[i];
                let shut = |p: usize| rows.rows[p].kind == RowKind::NoteFolder && !open.contains(&rows.rows[p].key());
                if row.parent.is_some_and(|p| hidden.contains(&p) || shut(p)) {
                    hidden.insert(i);
                    continue;
                }
                let h = row_height(row, &m, long.contains(&row.key()));
                let rect = Rect::from_min_size(Pos2::new(m.side, y), Vec2::new(row_w, h));
                // Members' indent stops at the cap; the notes' rows go on in smaller steps.
                let level = if row.kind.is_note() { row.level } else { row.level.min(m.cap) };
                let size = if row.parent.is_none() { m.avatar } else { m.sub_avatar };
                let indent = level.min(m.cap) as f32 * m.step + level.saturating_sub(m.cap) as f32 * DEEP_STEP;
                let left = rect.left() + m.pad + indent;
                let centre_y = if row.kind == RowKind::Pipeline { rect.top() + top_avatar_y(&m) } else { rect.top() + h / 2.0 };
                let avatar = Rect::from_min_size(Pos2::new(left, centre_y - size / 2.0), Vec2::new(size, size));
                let text_x = avatar.right() + m.gap;
                placed.push(Placed { row: i, rect, level, avatar, text_x, last: false });
                y += h;
            }
            // A card ending in a notes row has exactly as much room under that row's tile as
            // over its top row's: the last row ends there (its tile stays where it is, so the
            // notes' tiles keep their spacing), and so does the card.
            if placed.len() > before
                && let Some(last) = placed.last_mut()
            {
                last.last = true;
            }
            let top_gap = placed.get(before).filter(|_| placed.len() > before + 1).map(|first| first.avatar.top() - top);
            if let (Some(top_gap), Some(last)) = (top_gap, placed.last_mut())
                && rows.rows[last.row].kind.is_note()
            {
                y = last.avatar.bottom() + top_gap;
                last.rect.max.y = y;
            }
            cards.push((team.key, Rect::from_min_max(Pos2::new(m.side, top), Pos2::new(width - m.side, y))));
        }
    }
    let slots = branch_slots(&placed, rows, &m);
    Layout { metrics: m, headers, cards, rows: placed, slots, content_h: y + 14.0 }
}

/// How far short of its avatar a connector's arm stops.
const ARM_GAP: f32 = 3.0;

/// Where the connectors of the open teams in `placed` go: a connected row has its own `├`
/// or `└` from its connector's column (the centre of its parent's avatar; rows capped at the
/// deepest level share the column of the first of them) to just short of its own avatar,
/// meeting the avatar's vertical centre. Each parent's line comes down that column from
/// under its avatar to its last connected child, through the rows between and around an
/// avatar sitting on it; lines in one column merge. As
/// [`icons::icon_branch_part`](crate::ui::icons::icon_branch_part) slots (`true`: it ends there, an
/// L) and zero-width runs of plain line, in content coordinates like `placed`.
pub(super) fn branch_slots(placed: &[Placed], rows: &Rows, m: &Metrics) -> Vec<(Rect, bool)> {
    let mut out = Vec::new();
    let mut start = 0;
    while start < placed.len() {
        let team = rows.rows[placed[start].row].team;
        let len = placed[start..].iter().take_while(|p| rows.rows[p.row].team == team).count();
        if len > 1 {
            team_slots(&placed[start..start + len], rows, m, &mut out);
        }
        start += len;
    }
    out
}

/// A vertical run of line down `x`, from `top` to `bottom`.
type Run = (f32, f32, f32);

/// [`branch_slots`] for one open team's rows `group`, which are consecutive in `rows`.
fn team_slots(group: &[Placed], rows: &Rows, m: &Metrics, out: &mut Vec<(Rect, bool)>) {
    let n = group.len();
    let row = |i: usize| &rows.rows[group[i].row];
    // A row's parent's place in `group`: its rows aren't consecutive when the members are
    // hidden and the notes show.
    let parent = |i: usize| row(i).parent.and_then(|p| group.iter().position(|g| g.row == p));
    // The column each connected row's connector hangs off.
    let mut column: Vec<Option<f32>> = vec![None; n];
    for i in 0..n {
        let (Some(p), true) = (parent(i), row(i).linked) else { continue };
        let centre = group[p].avatar.center().x;
        let x = if group[p].level < group[i].level { centre } else { column[p].unwrap_or(centre) };
        column[i] = Some(if x < group[i].avatar.left() - ARM_GAP { x } else { group[i].avatar.left() - m.step / 2.0 });
    }
    // Each parent's line: its column, and its last connected child.
    let mut lines: Vec<(usize, f32, usize)> = Vec::new();
    for (i, col) in column.iter().enumerate() {
        let (Some(p), Some(x)) = (parent(i), *col) else { continue };
        match lines.iter_mut().find(|l| l.0 == p) {
            Some(l) => l.2 = i,
            None => lines.push((p, x, i)),
        }
    }
    // Per row: the columns lines run through it in, and the one a line leaves it down by.
    let mut through: Vec<Vec<f32>> = vec![Vec::new(); n];
    let mut lead_in: Vec<Option<f32>> = vec![None; n];
    for &(p, x, last) in &lines {
        lead_in[p] = Some(x);
        for r in p + 1..=last {
            if !(column[r].is_some() && parent(r) == Some(p)) {
                through[r].push(x);
            }
        }
    }
    let same = |a: f32, b: f32| (a - b).abs() < 0.01;
    for (i, p) in group.iter().enumerate() {
        let (top, bottom) = (p.rect.top(), p.rect.bottom());
        let around = |x: f32| p.avatar.left() <= x && x <= p.avatar.right();
        let mut runs: Vec<Run> = Vec::new();
        let mut last = row(i).last;
        let own = column[i];
        let mut cols = std::mem::take(&mut through[i]);
        // A line through its own column makes its connector a ├.
        if let Some(c) = own
            && cols.iter().any(|&x| same(x, c))
        {
            last = false;
        }
        if let (Some(c), Some(x)) = (own, lead_in[i])
            && same(c, x)
        {
            last = false;
            lead_in[i] = None;
        }
        cols.retain(|&x| !own.is_some_and(|c| same(x, c)));
        for &x in &cols {
            if around(x) {
                runs.push((x, top, p.avatar.top() - ARM_GAP));
                runs.push((x, p.avatar.bottom() + ARM_GAP, bottom));
            } else {
                runs.push((x, top, bottom));
            }
        }
        if let Some(x) = lead_in[i]
            && !cols.iter().any(|&c| same(c, x))
        {
            runs.push((x, if around(x) { p.avatar.bottom() + ARM_GAP } else { p.avatar.center().y }, bottom));
        }
        let arm = own.map(|c| {
            let reach = 2.0 * p.avatar.center().y - top;
            if !last {
                runs.push((c, reach, bottom));
            }
            // Less short of its tile where a deep row's tile is hardly past the column.
            let gap = ARM_GAP.min((p.avatar.left() - c) / 4.0);
            Rect::from_min_max(Pos2::new(c, top), Pos2::new(p.avatar.left() - gap, reach))
        });
        out.extend(merge_runs(runs));
        out.extend(arm.map(|r| (r, last)));
    }
}

/// `runs` as zero-width slots, those of one column that touch or overlap made one.
fn merge_runs(mut runs: Vec<Run>) -> Vec<(Rect, bool)> {
    runs.retain(|r| r.2 > r.1);
    runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut merged: Vec<Run> = Vec::new();
    for run in runs {
        match merged.last_mut() {
            Some(prev) if (prev.0 - run.0).abs() < 0.01 && run.1 <= prev.2 => prev.2 = prev.2.max(run.2),
            _ => merged.push(run),
        }
    }
    merged.into_iter().map(|(x, top, bottom)| (Rect::from_min_max(Pos2::new(x, top), Pos2::new(x, bottom)), false)).collect()
}
