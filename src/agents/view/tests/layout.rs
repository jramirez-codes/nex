//! Sections, rows, cards and connectors.

use super::*;
use crate::agents::view::layout::{CARD_GAP, Layout, Metrics, NARROW_W, branch_slots, layout, line_ys, row_height};
use crate::agents::view::rows::{Badge, Row, RowKind, Rows, Section, TeamSpan};
use std::collections::HashSet;
use std::sync::Arc;

/// One row to build: its kind, level, parent (an index in its team), and whether it's
/// linked and last.
pub(super) type Spec = (RowKind, usize, Option<usize>, bool, bool);

pub(super) const TOP: Spec = (RowKind::Agent, 0, None, false, false);
pub(super) const PIPE: Spec = (RowKind::Pipeline, 0, None, false, false);

/// A member `level` steps in, off row `parent` of its team.
pub(super) fn member(level: usize, parent: usize, last: bool) -> Spec {
    (RowKind::Sub, level, Some(parent), true, last)
}

/// A member that hangs off no connector (a pipeline an agent ran), at its parent's level.
pub(super) fn unlinked(level: usize, parent: usize) -> Spec {
    (RowKind::Sub, level, Some(parent), false, false)
}

/// `Rows` for `sections`, each a list of teams, each a list of row specs (the first its top
/// row). Panes are numbered from 1 in order.
pub(super) fn rows_of(sections: Vec<(Section, Vec<Vec<Spec>>)>) -> Rows {
    let mut rows = Vec::new();
    let mut teams = Vec::new();
    let mut spans = Vec::new();
    let mut pane = 1;
    for (section, list) in sections {
        let from = teams.len();
        for specs in list {
            let (start, team) = (rows.len(), teams.len());
            for &(kind, level, parent, linked, last) in &specs {
                pane += 1;
                rows.push(Row {
                    agent: Arc::new(agent(pane, None)),
                    kind,
                    team,
                    parent: parent.map(|p| start + p),
                    level,
                    linked,
                    last,
                    badge: Badge::Idle,
                    run_ring: None,
                    name: format!("a{pane}"),
                    // Something for line 2, so a top agent row is full height.
                    task: Some(format!("task {pane}")),
                    meta: Vec::new(),
                    steps: Vec::new(),
                    note: None,
                });
            }
            teams.push(TeamSpan { key: rows[start].key(), rows: start..rows.len(), notes: rows.len() });
        }
        spans.push((section, from..teams.len()));
    }
    Rows { generation: 0, notes_generation: 0, rows, teams, sections: spans, counts: Vec::new(), breathes: false, index: HashMap::new() }
}

/// One section holding one team.
pub(super) fn one_team(specs: Vec<Spec>) -> Rows {
    rows_of(vec![(Section::Pipelines, vec![specs])])
}

/// The key of team `t`'s top row.
pub(super) fn team_key(rows: &Rows, t: usize) -> AgentKey {
    rows.teams[t].key
}

pub(super) fn open_all(rows: &Rows) -> HashSet<AgentKey> {
    rows.teams.iter().map(|t| t.key).collect()
}

pub(super) const WIDE_W: f32 = 800.0;
const NARROW_PX: f32 = 400.0;

/// A pipeline of three stages, the middle one with two sub-agents.
pub(super) fn pipeline_specs() -> Vec<Spec> {
    vec![PIPE, member(1, 0, false), member(2, 1, false), member(2, 1, true), member(1, 0, false), member(1, 0, true)]
}

/// Each shown row's connector pieces as outline text, by column from the left: the
/// column's level (that of the avatar whose centre it is) and `├`/`└` for the row's own
/// connector, `│` for a line running through the row, `╷` for one starting under an avatar.
/// The plain run a `├` carries down to the row's bottom is part of the `├`, not shown.
fn outline(l: &Layout) -> Vec<String> {
    let level_of =
        |x: f32| l.rows.iter().find(|p| (p.avatar.center().x - x).abs() < 0.01).map(|p| p.level).unwrap_or_else(|| panic!("no avatar at {x}"));
    let mut pieces: Vec<Vec<(usize, char)>> = vec![Vec::new(); l.rows.len()];
    for &(r, last) in &l.slots {
        let i = l.rows.iter().position(|p| r.top() >= p.rect.top() && r.top() < p.rect.bottom()).expect("a slot in a row");
        let p = &l.rows[i];
        let carried = r.width() == 0.0
            && r.top() > p.rect.top()
            && l.slots.iter().any(|&(o, _)| o.width() > 0.0 && o.left() == r.left() && o.bottom() == r.top());
        let glyph = match (r.width() > 0.0, last, r.top() > p.rect.top()) {
            _ if carried => continue,
            (true, true, _) => '└',
            (true, false, _) => '├',
            (false, _, true) => '╷',
            (false, _, false) => '│',
        };
        pieces[i].push((level_of(r.left()), glyph));
    }
    pieces
        .into_iter()
        .map(|mut row| {
            row.sort_by_key(|&(level, _)| level);
            row.iter().map(|(level, glyph)| format!("{level}{glyph} ")).collect()
        })
        .collect()
}

fn texts(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// A pipeline is as tall as its kind; an agent's card and a member's row are their padding
/// and the lines they draw, the same pitch apart at every width.
#[test]
fn a_row_is_as_tall_as_its_lines() {
    let mut rows = rows_of(vec![(Section::Pipelines, vec![vec![PIPE, member(1, 0, true), TOP]])]);
    for m in [Metrics::WIDE, Metrics::NARROW] {
        assert_eq!(m.pitch, Metrics::WIDE.pitch, "the same spacing at every width");
        assert_eq!(row_height(&rows.rows[0], &m, false), m.pipeline_h);
        // With a task: title, task, meta (a wide member's task beside its name).
        let member_lines = if m.narrow { 3.0 } else { 2.0 };
        assert_eq!(row_height(&rows.rows[1], &m, false), 2.0 * m.sub_pad + member_lines * m.pitch);
        assert_eq!(row_height(&rows.rows[2], &m, false), 2.0 * m.agent_pad + 3.0 * m.pitch);
        assert_eq!(row_height(&rows.rows[2], &m, false), m.agent_h);
    }
    // Without: title and meta (a long title on two lines).
    for r in &mut rows.rows {
        r.task = None;
    }
    for m in [Metrics::WIDE, Metrics::NARROW] {
        assert_eq!(row_height(&rows.rows[1], &m, false), 2.0 * m.sub_pad + 2.0 * m.pitch);
        assert_eq!(row_height(&rows.rows[1], &m, false), m.sub_h);
        assert_eq!(row_height(&rows.rows[2], &m, false), 2.0 * m.agent_pad + 2.0 * m.pitch);
        assert_eq!(row_height(&rows.rows[2], &m, false), m.agent_short_h);
        assert_eq!(row_height(&rows.rows[2], &m, true), m.agent_h);
    }
}

#[test]
fn a_body_under_520_is_the_phones() {
    assert!(Metrics::for_width(519.0).narrow);
    assert!(!Metrics::for_width(520.0).narrow);
    assert_eq!(NARROW_W, 520.0);
    assert!(layout(&one_team(vec![TOP]), 519.0, &HashSet::new()).metrics.narrow);
    assert!(!layout(&one_team(vec![TOP]), 520.0, &HashSet::new()).metrics.narrow);
}

#[test]
fn sections_stack_with_their_headers_and_a_closed_team_shows_its_top_row() {
    let rows = rows_of(vec![
        (Section::Pipelines, vec![pipeline_specs()]),
        (Section::Status(Status::Working), vec![vec![TOP, member(1, 0, true)], vec![TOP]]),
    ]);
    let m = Metrics::WIDE;
    let closed = layout(&rows, WIDE_W, &HashSet::new());
    assert_eq!(closed.rows.iter().map(|p| p.row).collect::<Vec<_>>(), [0, 6, 8]);
    let h0 = Rect::from_min_size(Pos2::new(m.side, 0.0), Vec2::new(WIDE_W - 2.0 * m.side, m.section_h));
    assert_eq!(closed.headers[0], (Section::Pipelines, h0));
    assert_eq!(closed.rows[0].rect, Rect::from_min_size(Pos2::new(m.side, m.section_h), Vec2::new(WIDE_W - 2.0 * m.side, m.pipeline_h)));
    // The next header starts right under the closed pipeline's card.
    assert_eq!(closed.headers[1].1.top(), closed.rows[0].rect.bottom());
    assert_eq!(closed.rows[1].rect.top(), closed.headers[1].1.bottom());
    // The working team's card, then the lone agent's, a gap apart.
    assert_eq!(closed.rows[2].rect.top(), closed.rows[1].rect.bottom() + CARD_GAP);
    assert!(closed.slots.is_empty());

    let open = layout(&rows, WIDE_W, &HashSet::from([team_key(&rows, 0)]));
    assert_eq!(open.rows.iter().map(|p| p.row).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6, 8]);
    assert_eq!(open.rows[1].rect.top(), open.rows[0].rect.bottom());
    assert_eq!(open.rows[1].rect.height(), m.sub_h);
    let last_open = open.rows[5].rect.bottom();
    assert_eq!(open.headers[1].1.top(), last_open, "the next section starts below the last member");
    assert_eq!(open.headers[1].1.top() - closed.headers[1].1.top(), 5.0 * m.sub_h);
    // A lone agent has nothing to open.
    let lone = layout(&rows, WIDE_W, &open_all(&rows));
    assert_eq!(lone.rows.len(), 9);
}

#[test]
fn avatars_are_sized_by_top_or_member_and_set_in_by_level() {
    let rows = one_team(vec![(RowKind::Agent, 0, None, false, false), member(1, 0, false), (RowKind::Sub, 2, Some(1), true, true), unlinked(0, 0)]);
    let l = layout(&rows, WIDE_W, &open_all(&rows));
    let m = l.metrics;
    let at = |i: usize| &l.rows[i];
    assert_eq!(at(0).avatar.size(), Vec2::splat(m.avatar));
    assert_eq!(at(1).avatar.size(), Vec2::splat(m.sub_avatar));
    assert_eq!(at(0).avatar.left(), m.side + m.pad);
    assert_eq!(at(1).avatar.left(), m.side + m.pad + m.step);
    assert_eq!(at(2).avatar.left(), m.side + m.pad + 2.0 * m.step);
    assert_eq!(at(3).avatar.left(), m.side + m.pad, "an unlinked member sits at its parent's level");
    assert_eq!((at(1).level, at(2).level), (1, 2));
    // A top row's on its middle line, as on main's cards; a member's centred on its row, or
    // on the row without its links.
    assert_eq!(at(0).avatar.center().y, at(0).rect.top() + 37.0);
    assert_eq!(at(1).avatar.center().y, at(1).rect.center().y);
    assert_eq!(at(2).avatar.center().y, at(2).rect.top() + m.sub_h / 2.0);
    for p in &l.rows {
        assert_eq!(p.text_x, p.avatar.right() + m.gap);
    }
}

#[test]
fn levels_stop_at_the_cap() {
    let deep: Vec<Spec> = std::iter::once(TOP).chain((1..=6).map(|n| member(n, n - 1, true))).collect();
    let rows = one_team(deep);
    for (width, cap) in [(WIDE_W, 5), (NARROW_PX, 3)] {
        let l = layout(&rows, width, &open_all(&rows));
        assert_eq!(l.metrics.cap, cap);
        let levels: Vec<usize> = l.rows.iter().map(|p| p.level).collect();
        assert_eq!(levels, (0..=6).map(|n| n.min(cap)).collect::<Vec<_>>());
        let lefts: Vec<f32> = l.rows.iter().map(|p| p.avatar.left()).collect();
        assert_eq!(lefts[6], lefts[cap], "the deepest rows line up");
        assert_eq!(lefts[cap] - lefts[cap - 1], l.metrics.step);
    }
}

/// Each team is a card of its own, wide or narrow: round its top row and, while it's open,
/// its members; cards are [`CARD_GAP`] apart, and the first starts below the first header
/// (at the list's top), `side` in, so its border (stroked inside it) is never cut by the
/// pane's edge.
#[test]
fn each_team_is_a_card_round_its_rows() {
    let rows = rows_of(vec![(Section::Pipelines, vec![vec![PIPE, member(1, 0, true)]]), (Section::Status(Status::Idle), vec![vec![TOP], vec![TOP]])]);
    for width in [WIDE_W, NARROW_PX] {
        let l = layout(&rows, width, &open_all(&rows));
        let m = l.metrics;
        let span =
            |a: usize, b: usize| Rect::from_min_max(Pos2::new(m.side, l.rows[a].rect.top()), Pos2::new(width - m.side, l.rows[b].rect.bottom()));
        let cards: Vec<Rect> = l.cards.iter().map(|(_, r)| *r).collect();
        assert_eq!(cards, [span(0, 1), span(2, 2), span(3, 3)], "{width}");
        assert_eq!(l.cards[0].0, rows.teams[0].key);
        assert_eq!(cards[2].top() - cards[1].bottom(), CARD_GAP, "apart within a section");
        assert!(cards[0].bottom() <= l.headers[1].1.top());
        assert_eq!(l.headers[0].1.top(), 0.0, "the list starts at the body's top");
        assert!(cards[0].top() >= m.section_h && cards[0].left() >= 4.0 && cards[0].right() <= width - 4.0, "room for its border at the edges");
        let closed = layout(&rows, width, &HashSet::new());
        assert_eq!(
            closed.cards[0].1,
            Rect::from_min_max(Pos2::new(m.side, closed.rows[0].rect.top()), Pos2::new(width - m.side, closed.rows[0].rect.bottom()))
        );
    }
}

/// A top row's avatar is at the same place on every card, whatever is under its lines: a
/// pipeline's with its step bar as an agent's.
#[test]
fn a_top_rows_avatar_lines_up_with_its_first_lines() {
    let rows = rows_of(vec![(Section::Status(Status::Idle), vec![vec![TOP], vec![PIPE]])]);
    for width in [WIDE_W, NARROW_PX] {
        let l = layout(&rows, width, &open_all(&rows));
        let from_top = |i: usize| l.rows[i].avatar.center().y - l.rows[i].rect.top();
        assert_eq!(from_top(0), from_top(1));
    }
}

#[test]
fn the_content_ends_below_its_last_row() {
    for width in [WIDE_W, NARROW_PX] {
        let rows = one_team(pipeline_specs());
        let l = layout(&rows, width, &open_all(&rows));
        assert!(l.content_h > l.rows.last().unwrap().rect.bottom());
        let empty = layout(&rows_of(Vec::new()), width, &HashSet::new());
        assert!(empty.content_h > 0.0 && empty.rows.is_empty());
    }
}

/// A pipeline's three stages (├ ├ └), the middle one's two sub-agents a step further in,
/// its line running through them and merging with the stage's own.
#[test]
fn a_pipelines_stages_and_a_stages_sub_agents_hang_off_connectors() {
    let rows = one_team(pipeline_specs());
    let l = layout(&rows, WIDE_W, &open_all(&rows));
    assert_eq!(outline(&l), texts(&["0╷ ", "0├ 1╷ ", "0│ 1├ ", "0│ 1└ ", "0├ ", "0└ "]));
    // Each arm runs from its parent's column to just short of its avatar, level with it.
    for &(r, _) in l.slots.iter().filter(|(r, _)| r.width() > 0.0) {
        let p = l.rows.iter().find(|p| r.top() == p.rect.top()).unwrap();
        assert_eq!(r.right(), p.avatar.left() - 3.0);
        assert_eq!(r.center().y, p.avatar.center().y);
        assert!(r.left() < r.right() - 8.0, "room for the arm: {r:?}");
    }
    // A line's pieces in one column meet edge to edge, with no overlap.
    let top_x = l.rows[0].avatar.center().x;
    let mut pieces: Vec<Rect> = l.slots.iter().filter(|(r, _)| r.left() == top_x).map(|s| s.0).collect();
    pieces.sort_by(|a, b| a.top().total_cmp(&b.top()));
    assert!(pieces.windows(2).all(|w| w[0].bottom() <= w[1].top()), "{pieces:?}");
    let line = |from: usize, to: usize| (l.rows[from].avatar.bottom() + 3.0, l.rows[to].rect.bottom());
    assert_eq!(
        (pieces[0].top(), pieces.last().unwrap().bottom()),
        (line(0, 0).0 + 0.0, l.rows[5].rect.top() + 2.0 * (l.rows[5].avatar.center().y - l.rows[5].rect.top()))
    );
}

/// An agent with a plain helper (no connector, sitting on the agent's line) and a
/// sub-agent: the line goes around the helper's avatar, never through it, to the sub-agent.
#[test]
fn a_line_goes_round_an_avatar_sitting_on_it() {
    let rows = one_team(vec![TOP, unlinked(0, 0), member(1, 0, true)]);
    let l = layout(&rows, WIDE_W, &open_all(&rows));
    let x = l.rows[0].avatar.center().x;
    let helper = &l.rows[1];
    assert!(helper.avatar.left() < x && x < helper.avatar.right(), "the helper's avatar is on the line");
    let run = |top: f32, bottom: f32| (Rect::from_min_max(Pos2::new(x, top), Pos2::new(x, bottom)), false);
    let arm = Rect::from_min_max(
        Pos2::new(x, l.rows[2].rect.top()),
        Pos2::new(l.rows[2].avatar.left() - 3.0, l.rows[2].rect.top() + 2.0 * (l.rows[2].avatar.center().y - l.rows[2].rect.top())),
    );
    assert_eq!(
        l.slots,
        [
            run(l.rows[0].avatar.bottom() + 3.0, l.rows[0].rect.bottom()),
            run(helper.rect.top(), helper.avatar.top() - 3.0),
            run(helper.avatar.bottom() + 3.0, helper.rect.bottom()),
            (arm, true),
        ]
    );
}

/// Rows past the cap line up with the deepest and hang off one column: the first capped
/// row's, with a line on into the next. Compared with the same tree where it all fits.
#[test]
fn rows_past_the_cap_hang_off_one_column() {
    let specs = vec![
        TOP,
        unlinked(0, 0),
        member(1, 1, false),
        member(1, 1, false),
        member(2, 3, false),
        member(2, 3, true),
        member(3, 5, true),
        member(4, 6, true),
        member(1, 1, true),
    ];
    let rows = one_team(specs);
    let wide = layout(&rows, WIDE_W, &open_all(&rows));
    assert_eq!(wide.rows.iter().map(|p| p.level).collect::<Vec<_>>(), [0, 0, 1, 1, 2, 2, 3, 4, 1]);
    assert_eq!(outline(&wide), texts(&["", "0╷ ", "0├ ", "0├ 1╷ ", "0│ 1├ ", "0│ 1└ 2╷ ", "0│ 2└ 3╷ ", "0│ 3└ ", "0└ "]));
    // Phone-narrow: three levels, so the last two rows share the level-3 avatar column and
    // hang off the level-2 row's column.
    let narrow = layout(&rows, NARROW_PX, &open_all(&rows));
    assert_eq!(narrow.rows.iter().map(|p| p.level).collect::<Vec<_>>(), [0, 0, 1, 1, 2, 2, 3, 3, 1]);
    assert_eq!(outline(&narrow), texts(&["", "0╷ ", "0├ ", "0├ 1╷ ", "0│ 1├ ", "0│ 1└ 2╷ ", "0│ 2├ ", "0│ 2└ ", "0└ "]));
    // The capped rows' own connectors are one column, none of them backwards.
    let col = narrow.rows[5].avatar.center().x;
    let own: Vec<(f32, bool)> = narrow
        .slots
        .iter()
        .filter(|(r, _)| r.width() > 0.0 && r.top() >= narrow.rows[6].rect.top() && r.top() < narrow.rows[8].rect.top())
        .map(|&(r, l)| (r.left(), l))
        .collect();
    assert_eq!(own, [(col, false), (col, true)]);
    assert!(narrow.slots.iter().all(|(r, _)| r.width() >= 0.0 && r.height() >= 0.0));
    // Nothing runs through a row's avatar.
    for &(r, _) in narrow.slots.iter().filter(|(r, _)| r.width() == 0.0) {
        for p in &narrow.rows {
            let inside = p.avatar.left() < r.left() && r.left() < p.avatar.right();
            assert!(!inside || r.bottom() <= p.avatar.top() || r.top() >= p.avatar.bottom(), "{r:?} through {:?}", p.avatar);
        }
    }
}

#[test]
fn a_closed_team_has_no_connectors_and_a_lone_row_neither() {
    let rows = rows_of(vec![(Section::Pipelines, vec![pipeline_specs(), vec![TOP]])]);
    assert!(layout(&rows, WIDE_W, &HashSet::new()).slots.is_empty());
    let l = layout(&rows, WIDE_W, &HashSet::from([team_key(&rows, 1)]));
    assert!(l.slots.is_empty(), "the open team has no members");
    assert!(!layout(&rows, WIDE_W, &HashSet::from([team_key(&rows, 0)])).slots.is_empty());
    assert!(branch_slots(&[], &rows, &Metrics::WIDE).is_empty());
}

/// A top agent row with nothing for line 2 is shorter, its avatar centred on its name and
/// meta lines; one whose title runs on into line 2 is full height.
#[test]
fn a_top_row_with_nothing_for_line_2_is_shorter() {
    let mut rows = rows_of(vec![(Section::Status(Status::Idle), vec![vec![TOP], vec![TOP]])]);
    for r in &mut rows.rows {
        r.task = None;
    }
    let long = HashSet::from([rows.rows[1].key()]);
    for width in [WIDE_W, NARROW_PX] {
        let l = crate::agents::view::layout::layout_titled(&rows, width, &HashSet::new(), &long);
        let m = l.metrics;
        assert_eq!(l.rows[0].rect.height(), m.agent_short_h);
        assert!(m.agent_short_h < m.agent_h);
        assert_eq!(l.rows[0].avatar.center().y, l.rows[0].rect.center().y);
        assert_eq!(l.rows[1].rect.height(), m.agent_h, "its title runs on into line 2");
    }
}

/// A body narrower than `NARROW_W` gets the phone's metrics (three levels, tighter), one as
/// wide or wider the desktop's (five levels), however wide.
#[test]
fn the_metrics_are_narrow_below_the_threshold_and_wide_from_it() {
    let below = Metrics::for_width(NARROW_W - 1.0);
    assert!(below.narrow);
    assert_eq!((below.cap, below.side), (Metrics::NARROW.cap, Metrics::NARROW.side));
    for width in [NARROW_W, NARROW_W + 1.0, 2000.0] {
        let m = Metrics::for_width(width);
        assert!(!m.narrow, "{width}");
        assert_eq!((m.cap, m.side), (Metrics::WIDE.cap, Metrics::WIDE.side));
    }
    assert_ne!(Metrics::NARROW.cap, Metrics::WIDE.cap);
}

/// A top agent row with no task is shorter than one with a task; `long` (a title running on
/// into line 2) makes it as tall as one with a task, which `long` doesn't change; a pipeline
/// is the same either way.
#[test]
fn a_top_agent_row_is_short_without_a_task_unless_its_title_is_long() {
    let mut rows = rows_of(vec![(Section::Pipelines, vec![vec![PIPE], vec![TOP]])]);
    for m in [Metrics::WIDE, Metrics::NARROW] {
        let with = row_height(&rows.rows[1], &m, false);
        assert_eq!(row_height(&rows.rows[1], &m, true), with, "a task already fills line 2");
        assert_eq!(with, m.agent_h);
        assert_eq!(row_height(&rows.rows[0], &m, true), row_height(&rows.rows[0], &m, false));
    }
    rows.rows[1].task = None;
    for m in [Metrics::WIDE, Metrics::NARROW] {
        let short = row_height(&rows.rows[1], &m, false);
        assert!(short < m.agent_h);
        assert_eq!(short, m.agent_short_h);
        assert_eq!(row_height(&rows.rows[1], &m, true), m.agent_h, "long: as tall as with a task");
    }
}

/// The lines of every kind of row, with and without a task, wide and narrow, go top to
/// bottom inside the row, a pitch apart and centred on it.
#[test]
fn a_rows_lines_are_in_order_inside_the_row_and_centred() {
    let mut rows = rows_of(vec![(Section::Pipelines, vec![vec![PIPE, member(1, 0, true), TOP]])]);
    for tasked in [true, false] {
        for r in &mut rows.rows {
            r.task = tasked.then(|| "task".to_string());
        }
        for m in [Metrics::WIDE, Metrics::NARROW] {
            for row in &rows.rows {
                let h = row_height(row, &m, false);
                let ys = line_ys(row.kind, &m, h);
                assert!(!ys.is_empty());
                assert!(ys.windows(2).all(|w| w[1] > w[0]), "{:?} {ys:?}", row.kind);
                assert!(ys.iter().all(|&y| y > 0.0 && y < h), "{:?} {ys:?} in {h}", row.kind);
                for w in ys.windows(2) {
                    assert_eq!(w[1] - w[0], m.pitch);
                }
                assert_eq!(ys[0] + ys[ys.len() - 1], h, "centred on the row");
            }
        }
    }
    // A taller row has more lines than a short one.
    let m = Metrics::WIDE;
    assert!(line_ys(RowKind::Agent, &m, m.agent_h).len() > line_ys(RowKind::Agent, &m, m.agent_short_h).len());
}

/// Rows go top to bottom without overlapping, each section's header right above its first
/// row and below the section before, and the content reaches below the last row.
#[test]
fn rows_stack_top_to_bottom_under_their_headers_and_the_content_clears_the_last() {
    let rows = rows_of(vec![
        (Section::Pipelines, vec![pipeline_specs()]),
        (Section::Status(Status::Working), vec![vec![TOP, member(1, 0, true)], vec![TOP]]),
        (Section::Status(Status::Idle), vec![vec![TOP]]),
    ]);
    for width in [WIDE_W, NARROW_PX] {
        let l = layout(&rows, width, &open_all(&rows));
        assert_eq!(l.rows.len(), rows.rows.len());
        for pair in l.rows.windows(2) {
            assert!(pair[1].rect.top() >= pair[0].rect.bottom(), "{pair:?}");
        }
        assert_eq!(l.headers.len(), 3);
        let mut above = 0.0;
        for (i, (section, header)) in l.headers.iter().enumerate() {
            assert_eq!(*section, rows.sections[i].0);
            let first_team = &rows.teams[rows.sections[i].1.start];
            let first = l.rows.iter().find(|p| p.row == first_team.rows.start).unwrap();
            assert_eq!(header.bottom(), first.rect.top(), "the header sits right above its first row");
            assert!(header.top() >= above, "below the section before");
            above = l.rows.iter().filter(|p| p.rect.top() < header.bottom()).map(|p| p.rect.bottom()).fold(0.0, f32::max);
        }
        let last = l.rows.last().unwrap().rect.bottom();
        assert!(l.content_h >= last, "{} < {last}", l.content_h);
    }
}
