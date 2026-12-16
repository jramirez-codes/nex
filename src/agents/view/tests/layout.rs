//! Where things go: connectors and their lines, grid cells, capsules, rows and levels.

use super::*;

/// A pipeline's card: its stages one step in, so each tile starts right of the column the
/// connector comes down; a stage's sub-agent one more, off a line from under the stage's
/// tile, with the pipeline's own line running on past it to the next stage.
#[test]
fn a_pipelines_stages_hang_off_it_by_one_connector_each() {
    let mut pipe = agent(1, None);
    pipe.kind = AgentKind::Pipeline;
    let stage = |pane| Agent { team: Team { role: Some(format!("s{pane}")), ..agent(pane, Some(1)).team }, ..agent(pane, Some(1)) };
    let sub = |pane, parent| Agent { team: Team { sub: true, ..agent(pane, Some(parent)).team }, ..agent(pane, Some(parent)) };
    let teams = groups(&Agents::new(vec![pipe, stage(2), sub(4, 2), stage(3)]));
    let g = &teams[0];
    let levels = |cap| g.branches().iter().map(|b| row_level(b, cap)).collect::<Vec<_>>();
    assert_eq!(levels(5), [1, 2, 1]);

    let list = Rect::from_min_size(Pos2::new(100.0, 0.0), Vec2::new(600.0, 3.0 * ROW_H));
    let column = |level: usize| list.left() + 12.0 + row_indent(level) + 13.0;
    let tile_left = |level: usize| list.left() + 12.0 + row_indent(level);
    assert!(tile_left(1) - column(0) >= 8.0, "room for the arm: {} vs {}", tile_left(1), column(0));
    let slot = |i: usize, level: usize| {
        Rect::from_min_max(Pos2::new(column(level - 1), i as f32 * ROW_H), Pos2::new(tile_left(level) - 3.0, (i + 1) as f32 * ROW_H))
    };
    let run = |x: f32, top: f32, bottom: f32| Rect::from_min_max(Pos2::new(x, top), Pos2::new(x, bottom));
    let lead_in = run(column(1), ROW_H / 2.0 + 16.0, ROW_H);
    let past = run(column(0), ROW_H, 2.0 * ROW_H);
    assert_eq!(branch_slots(list, &g.branches(), 3), [(slot(0, 1), false), (lead_in, false), (past, false), (slot(1, 2), true), (slot(2, 1), true)]);
    // The separators clear the lines: each starts at its row's text, right of its column.
    assert!(levels(5).iter().all(|&l| row_text_x(list.left(), l) > column(l - 1)));

    // Cut off after the first stage: its line still runs on, out of the list.
    assert_eq!(branch_slots(list, &g.branches(), 1), [(slot(0, 1), false)]);
}

/// A pipeline nested in a pipeline, its list at a fractional place and any scale: every
/// piece of one connector line (├, └ and the runs between) lands on the same pixel column,
/// at each depth, and each piece starts on the pixel boundary the one above it ends on.
#[test]
fn a_connector_lines_pieces_stack_into_one_pixel_column_at_every_depth() {
    let stage = |pane, parent| Agent { team: Team { role: Some(format!("s{pane}")), ..agent(pane, Some(parent)).team }, ..agent(pane, Some(parent)) };
    let inner = Agent { kind: AgentKind::Pipeline, ..stage(2, 1) };
    let deeper = Agent { kind: AgentKind::Pipeline, ..stage(4, 2) };
    let teams = groups(&Agents::new(vec![pipeline(1, Status::Idle), inner, deeper, stage(6, 4), stage(7, 4), stage(5, 2), stage(8, 5), stage(3, 1)]));
    let g = &teams[0];
    assert_eq!(g.members.iter().map(|m| m.depth).collect::<Vec<_>>(), [1, 2, 3, 3, 2, 3, 1]);
    for ppp in [1.0, 1.25, 1.5, 2.0, 2.625, 3.0] {
        for origin in [Pos2::new(100.0, 0.0), Pos2::new(57.37, 211.61), Pos2::new(18.5, 0.25)] {
            let list = Rect::from_min_size(origin, Vec2::new(600.0, 7.0 * ROW_H));
            // Each slot's vertical piece, by the column its slot is at.
            let mut columns: Vec<(f32, Vec<Rect>)> = Vec::new();
            for (r, last) in branch_slots(list, &g.branches(), 7) {
                let stem =
                    if r.width() > 0.0 { icons::branch_geometry(r, last, ppp).stem } else { icons::branch_stem(r.left(), r.top(), r.bottom(), ppp) };
                match columns.iter_mut().find(|(x, _)| *x == r.left()) {
                    Some((_, pieces)) => pieces.push(stem),
                    None => columns.push((r.left(), vec![stem])),
                }
            }
            assert_eq!(columns.len(), 3, "one column a level");
            for (_, pieces) in &mut columns {
                pieces.sort_by(|a, b| a.top().total_cmp(&b.top()));
                assert!(pieces.len() >= 2, "{pieces:?}");
                for w in pieces.windows(2) {
                    assert_eq!((w[0].left(), w[0].right()), (w[1].left(), w[1].right()), "one column at {ppp}x: {pieces:?}");
                    // Pieces of one line meet edge to edge; separate lines in the column
                    // (two pipelines' stages) leave a gap but never overlap.
                    assert!(w[0].bottom() <= w[1].top(), "no overlap at {ppp}x: {pieces:?}");
                }
            }
        }
    }
}

/// The lines a list draws in an agent's card with pipelines, stages, helpers and sub-agents
/// mixed: the pipeline the agent ran sits at its level with no connector, its stages hang
/// off it (the line leaving from under its tile), a stage's sub-agent and the helper it
/// spawned off the stage. Each row's own piece and the runs through it, as an outline's text.
#[test]
fn a_mixed_tree_draws_its_lines_at_every_depth() {
    let stage = |pane, parent| Agent { team: Team { role: Some(format!("s{pane}")), ..agent(pane, Some(parent)).team }, ..agent(pane, Some(parent)) };
    let sub = |pane, parent| Agent { team: Team { sub: true, ..agent(pane, Some(parent)).team }, ..agent(pane, Some(parent)) };
    let agents = vec![
        agent(1, None),
        Agent { kind: AgentKind::Pipeline, ..agent(2, Some(1)) },
        stage(3, 2),
        sub(4, 3),
        agent(5, Some(3)),
        stage(6, 2),
        sub(7, 1),
    ];
    let teams = groups(&Agents::new(agents));
    let g = &teams[0];
    let list = Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 6.0 * ROW_H));
    let column = |x: f32| (0..6).find(|&l| (list.left() + 12.0 + row_indent(l) + 13.0 - x).abs() < 0.01).unwrap();
    // Per row: each piece's column, `├`/`└` for its own and `│` for a run through it
    // (lead-ins, which start under the tile, as `╷`).
    let mut rows = vec![String::new(); 6];
    for (r, last) in branch_slots(list, &g.branches(), 6) {
        let i = (r.top() / ROW_H).floor() as usize;
        let glyph = match (r.width() > 0.0, last, r.top() > i as f32 * ROW_H) {
            (true, true, _) => '└',
            (true, false, _) => '├',
            (false, _, true) => '╷',
            (false, _, false) => '│',
        };
        rows[i].push_str(&format!("{}{glyph} ", column(r.left())));
    }
    let panes: Vec<u64> = g.members.iter().map(|m| num(m.agent.pane)).collect();
    assert_eq!(panes, [2, 3, 4, 5, 6, 7]);
    assert_eq!(g.branches().iter().map(|b| row_level(b, 3)).collect::<Vec<_>>(), [0, 1, 2, 2, 1, 1]);
    assert_eq!(rows, ["0╷ ", "0├ 1╷ ", "0│ 1├ ", "0│ 1└ ", "0└ ", "0└ "]);
}

/// The feature pipeline as an agent runs it: its stages hang off its row, and the parts a
/// build stage started with `nex-host spawn` hang off that stage, each a step further in,
/// down to a part's own helper's helper.
#[test]
fn a_pipelines_stages_and_the_helpers_they_spawned_draw_their_connectors() {
    let working = |a: Agent| Agent { status: Status::Working, ..a };
    let agents = vec![
        agent(1, None),
        Agent { kind: AgentKind::Pipeline, ..agent(2, Some(1)) },
        working(agent(3, Some(2))),
        working(agent(4, Some(2))),
        agent(5, Some(4)),
        agent(6, Some(4)),
        agent(7, Some(6)),
        agent(8, Some(7)),
        agent(9, Some(2)),
    ];
    let teams = groups(&Agents::new(agents));
    let g = &teams[0];
    assert_eq!(g.members.iter().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), [2, 3, 4, 5, 6, 7, 8, 9]);
    assert_eq!(g.branches().iter().map(|b| row_level(b, 5)).collect::<Vec<_>>(), [0, 1, 1, 2, 2, 3, 4, 1]);
    let list = Rect::from_min_size(Pos2::new(40.0, 120.0), Vec2::new(700.0, 8.0 * ROW_H));
    assert_eq!(outline(list, g, 8), ["0╷ ", "0├ ", "0├ 1╷ ", "0│ 1├ ", "0│ 1└ 2╷ ", "0│ 2└ 3╷ ", "0│ 3└ ", "0└ "]);
    // In a phone-narrow list the deepest rows line up at the cap, hung off one column.
    let narrow = Rect::from_min_size(Pos2::new(40.0, 120.0), Vec2::new(360.0, 8.0 * ROW_H));
    assert_eq!(g.branches().iter().map(|b| row_level(b, indent_cap(360.0))).collect::<Vec<_>>(), [0, 1, 1, 2, 2, 3, 3, 1]);
    let rows = outline(narrow, g, 8);
    assert_eq!(rows, ["0╷ ", "0├ ", "0├ 1╷ ", "0│ 1├ ", "0│ 1└ 2╷ ", "0│ 2├ ", "0│ 2└ ", "0└ "]);
}

/// The card's lead's own line, past a pipeline it ran that sits on it: around the
/// pipeline's tile, never through it, and on to the sub-agent after it.
#[test]
fn a_leads_line_goes_round_a_pipeline_sitting_on_it() {
    let sub = |pane, parent| Agent { team: Team { sub: true, ..agent(pane, Some(parent)).team }, ..agent(pane, Some(parent)) };
    let working = |a: Agent| Agent { status: Status::Working, ..a };
    let agents = vec![agent(1, None), working(sub(2, 1)), working(Agent { kind: AgentKind::Pipeline, ..agent(3, Some(1)) }), sub(4, 1)];
    let teams = groups(&Agents::new(agents));
    let g = &teams[0];
    assert_eq!(g.members.iter().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), [2, 3, 4]);
    let list = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 3.0 * ROW_H));
    let x = 12.0 + 13.0;
    let mid = ROW_H + ROW_H / 2.0;
    let run = |top: f32, bottom: f32| (Rect::from_min_max(Pos2::new(x, top), Pos2::new(x, bottom)), false);
    let slots = branch_slots(list, &g.branches(), 3);
    assert_eq!(slots[1..3], [run(ROW_H, mid - 16.0), run(mid + 16.0, 2.0 * ROW_H)]);
    assert_eq!((slots[0].1, slots[3].1, slots.len()), (false, true, 4), "├ then └");
}

/// Past the levels it indents (three in a phone-narrow list), a row lines up with the
/// deepest and hangs off that level's column: the line runs on into it, never through a tile.
#[test]
fn rows_deeper_than_the_cap_line_up_and_keep_their_connector() {
    let chain: Vec<Agent> = (1..=6).map(|p| Agent { team: Team { sub: p > 1, ..agent(p, (p > 1).then(|| p - 1)).team }, ..agent(p, None) }).collect();
    let teams = groups(&Agents::new(chain));
    let g = &teams[0];
    assert_eq!((indent_cap(360.0), indent_cap(700.0)), (3, 5));
    let narrow = Rect::from_min_size(Pos2::ZERO, Vec2::new(360.0, 5.0 * ROW_H));
    let branches = g.branches();
    assert_eq!(branches.iter().map(|b| row_level(b, 3)).collect::<Vec<_>>(), [1, 2, 3, 3, 3]);
    let tile_left = |level: usize| 12.0 + row_indent(level);
    for (r, _) in branch_slots(narrow, &g.branches(), 5) {
        let i = (r.top() / ROW_H).floor() as usize;
        let level = row_level(&branches[i], 3);
        // Nothing runs through a row's tile (a lead-in starts under it).
        let tile_y = (i as f32 * ROW_H + ROW_H / 2.0 - 13.0, i as f32 * ROW_H + ROW_H / 2.0 + 13.0);
        let beside = r.left() < tile_left(level) || r.left() > tile_left(level) + 26.0;
        assert!(beside || r.top() >= tile_y.1 || r.bottom() <= tile_y.0, "row {i}: {r:?}");
    }
    // The capped rows' own pieces are one column, a ├ into the next and an └ at the end.
    let own: Vec<(f32, bool)> =
        branch_slots(narrow, &g.branches(), 5).into_iter().filter(|(r, _)| r.width() > 0.0).map(|(r, l)| (r.left(), l)).collect();
    let col2 = 12.0 + row_indent(2) + 13.0;
    assert_eq!(&own[2..], [(col2, false), (col2, false), (col2, true)]);
}

#[test]
fn a_closed_team_is_a_cell_of_the_grid_and_spans_the_row_when_open() {
    // Two single cards, two teams (8 and 2 helpers), another single: 2 columns at 700.
    let mut agents = vec![agent(1, None), agent(2, None), agent(3, None), agent(4, None), agent(9, None)];
    agents.extend((10..18).map(|p| agent(p, Some(3))));
    agents.extend((20..22).map(|p| agent(p, Some(4))));
    let teams = groups(&Agents::new(agents));
    let closed = layout(&teams, 700.0, &HashMap::new());
    let rect = |l: &Layout<Group>, id| l.cards.iter().find(|(g, _)| g.key() == key(id)).unwrap().1;
    assert_eq!(closed.cards.len(), 5, "helpers are inside their team's card");
    let (t3, t4) = (rect(&closed, 3), rect(&closed, 4));
    assert_eq!((t3.width(), t3.height()), (rect(&closed, 1).width(), CARD_H + STRIP_H), "as wide as a card, taller");
    assert!(t3.width() < 400.0 && t3.top() == t4.top(), "the teams share a row");
    let singles = [1, 2, 9].map(|k| rect(&closed, k));
    assert!(singles.iter().all(|r| r.top() > t3.bottom()), "singles come after, on rows of their own");
    assert!(singles[0].top() == singles[1].top() && singles[2].top() > singles[0].bottom());

    let open = layout(&teams, 700.0, &HashMap::from([(key(3), false)]));
    let o3 = rect(&open, 3);
    assert_eq!((o3.width(), o3.height()), (700.0, CARD_H + 2.0 + ROWS_SHOWN as f32 * ROW_H + MORE_H + LIST_INSET), "open, it spans the row");
    assert!(rect(&open, 4).top() > o3.bottom(), "nothing beside an open team");
    let all = layout(&teams, 700.0, &HashMap::from([(key(3), true)]));
    assert_eq!(rect(&all, 3).height(), CARD_H + 2.0 + 8.0 * ROW_H + MORE_H + LIST_INSET);
    assert!(all.content_h > open.content_h && open.content_h > closed.content_h);
    assert_eq!(row_rect(o3, 1).top() - row_rect(o3, 0).top(), ROW_H);

    // One column (a phone): every card is the full width, as before.
    let narrow = layout(&teams, 320.0, &HashMap::new());
    assert!(narrow.cards.iter().all(|(_, r)| r.width() == 320.0));
}

#[test]
fn capsules_are_laid_along_the_strip_with_a_count_for_the_rest() {
    let stage = |pane, role: &str| {
        let mut a = agent(pane, Some(1));
        a.team.role = Some(role.into());
        a
    };
    let (b1, b2, merge, other) = (stage(2, "build"), stage(3, "build"), stage(4, "merge"), agent(5, Some(1)));
    let (b1, b2, merge, other) = (Arc::new(b1), Arc::new(b2), Arc::new(merge), Arc::new(other));
    let stages = [Step::Stage(Arc::clone(&b1)), Step::Stage(b2), Step::Stage(Arc::clone(&merge))];
    // The builders side by side, a hairline on to the merge stage.
    let laid = capsule_layout(&stages, &[60.0, 60.0, 60.0], 300.0);
    assert_eq!(laid, CapsuleLayout { xs: vec![0.0, 66.0, 142.0], joins: vec![(129.0, 139.0)], more: None });
    // The last one fits exactly; a point less and it's a +1 after the builders.
    assert_eq!(capsule_layout(&stages, &[60.0, 60.0, 60.0], 202.0).more, None);
    let tight = capsule_layout(&stages, &[60.0, 60.0, 60.0], 201.0);
    assert_eq!(tight, CapsuleLayout { xs: vec![0.0, 66.0], joins: vec![], more: Some((132.0, 1)) });
    // Room is kept for the +N while agents are left: here only the first fits beside it.
    let narrow = capsule_layout(&stages, &[60.0, 60.0, 60.0], 170.0);
    assert_eq!((narrow.xs, narrow.more), (vec![0.0], Some((66.0, 2))));
    assert_eq!(capsule_layout(&stages, &[60.0, 60.0, 60.0], 40.0).more, Some((0.0, 3)), "nothing fits");

    // A helper, then a pipeline's name before its stages (a name is no agent).
    let nested = [Step::Helper(other), Step::Heading("feature".into()), Step::Stage(b1), Step::Stage(merge)];
    let laid = capsule_layout(&nested, &[50.0, 40.0, 60.0, 60.0], 400.0);
    assert_eq!(laid, CapsuleLayout { xs: vec![0.0, 64.0, 112.0, 188.0], joins: vec![(175.0, 185.0)], more: None });
    assert_eq!(capsule_layout(&nested, &[50.0, 40.0, 60.0, 60.0], 150.0).more, Some((56.0, 2)));
}
