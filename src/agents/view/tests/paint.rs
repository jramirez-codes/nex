//! What's painted: tiles moving and breathing, their rings, and connectors.

use super::*;

#[test]
fn only_a_running_pipelines_tile_moves_and_only_with_animations_on() {
    let t = 0.3;
    assert!(pipeline(1, Status::Working).tile_phase(true, t).is_some());
    assert_eq!(pipeline(1, Status::Working).tile_phase(false, t), None, "animations off");
    for status in [Status::Idle, Status::Done, Status::NeedsYou] {
        assert_eq!(pipeline(1, status).tile_phase(true, t), None, "{status:?}");
    }
    let claude = Agent { status: Status::Working, ..agent(1, None) };
    assert_eq!(claude.tile_phase(true, t), None, "only pipelines have a moving tile");
    // The phase goes round once every cycle.
    let p = pipeline(1, Status::Working);
    assert_eq!(p.tile_phase(true, 0.0), p.tile_phase(true, icons::PIPELINE_CYCLE));
}

#[test]
fn a_running_pipeline_keeps_its_card_breathing() {
    let working = |pane, parent| Agent { status: Status::Working, ..agent(pane, parent) };
    // A pipeline whose stage is working: its card says Working, its tile moves.
    let agents = Agents::new(vec![pipeline(1, Status::Working), working(2, Some(1)), agent(3, Some(1))]);
    let teams = groups(&agents);
    let g = teams.iter().find(|g| g.key() == key(1)).unwrap();
    assert!(g.is_team() && team_breathes(g));
    assert!(g.lead.tile_phase(true, 0.2).is_some());
    // A pipeline in an idle agent's team, its runner printing between stages: the card
    // is idle, but the pipeline's row shows it working, its tile moving.
    let nested = Agent { team: Team { parent: Some(key(1)), role: None, started: 2, sub: false }, ..pipeline(2, Status::Working) };
    let agents = Agents::new(vec![agent(1, None), nested, agent(3, Some(2))]);
    let teams = groups(&agents);
    let g = teams.iter().find(|g| g.key() == key(1)).unwrap();
    assert!(g.lead.status == Status::Idle && team_breathes(g));
    // Nothing working: still.
    let agents = Agents::new(vec![pipeline(1, Status::Idle), agent(2, Some(1))]);
    assert!(groups(&agents).iter().all(|g| !team_breathes(g)));
}

#[test]
fn a_pipeline_tile_keeps_moving_while_a_stage_works() {
    let with = |pane, status| Agent { status, ..agent(pane, Some(1)) };
    // The pipeline's card and whether its tile's dots move.
    let state = |agents: &Agents| {
        let g = groups(agents).into_iter().find(|g| g.key() == key(1)).unwrap();
        let stages: Vec<Agent> = g.direct().map(|m| (*m.agent).clone()).collect();
        let (_, _, moving) = pipeline_state(&stages.iter().collect::<Vec<_>>()).unwrap();
        (g, moving)
    };
    // Build done (not looked at yet), merge working: the card says Done, but it runs on.
    let agents = Agents::new(vec![pipeline(1, Status::Idle), with(2, Status::Done), with(3, Status::Working)]);
    let (g, moving) = state(&agents);
    assert_eq!(g.lead.status, Status::Done, "Done outranks Working");
    assert!(moving && team_breathes(&g));
    // Merge needs you, nothing works: the tile is still, the badge breathes.
    let agents = Agents::new(vec![pipeline(1, Status::Idle), with(2, Status::Done), with(3, Status::NeedsYou)]);
    let (g, moving) = state(&agents);
    assert!(!moving && team_breathes(&g));
    // Every stage done: still.
    let agents = Agents::new(vec![pipeline(1, Status::Idle), with(2, Status::Done), with(3, Status::Done)]);
    let (g, moving) = state(&agents);
    assert!(!moving && !team_breathes(&g));
    let agents = Agents::new(vec![pipeline(1, Status::Idle), with(2, Status::Idle), with(3, Status::Done)]);
    let (g, moving) = state(&agents);
    assert!(!moving && !team_breathes(&g));
}

#[test]
fn a_pipelines_tile_rings_its_finished_stages_and_a_finished_stage_draws_its_tick() {
    use crate::agents::motion::{Badge, MOVE, POP, TICK};
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, true);
    let stage = |pane, status| Agent { status, ..agent(pane, Some(1)) };
    let mut agents =
        vec![Agent { kind: AgentKind::Pipeline, ..agent(1, None) }, stage(2, Status::Idle), stage(3, Status::Working), stage(4, Status::Working)];
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    for _ in 0..2 {
        frame(&ctx, &mut pane, &Agents::new(agents.clone()), &mut time, vec![]);
    }
    fn card(pane: &AgentsPane) -> &crate::agents::motion::CardMotion {
        &pane.view.motion.cards[&key(1)]
    }
    assert!((card(&pane).tile.ring(time) - 1.0 / 3.0).abs() < 1e-6, "1 of 3 stages finished");
    assert!(card(&pane).tile.badge(time).is_none());

    // Stage 3 finishes: the ring eases on to 2 of 3 and the stage's capsule draws its tick.
    agents[2].status = Status::Done;
    let list = Agents::new(agents.clone());
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let started = time;
    assert_eq!(pane.view.motion.teams[&key(1)].tick(time, key(3)), 0.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let ring = card(&pane).tile.ring(time);
    assert!(1.0 / 3.0 < ring && ring < 2.0 / 3.0, "on its way: {ring}");
    assert!(card(&pane).busy(time) && pane.view.motion.teams[&key(1)].busy(time));
    while time < started + MOVE.max(TICK) {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!((card(&pane).tile.ring(time) - 2.0 / 3.0).abs() < 1e-6);
    assert_eq!(pane.view.motion.teams[&key(1)].tick(time, key(3)), 1.0);
    // The team is Done (an unseen stage finished), but stage 4 still works: no tick yet.
    assert_eq!(pane.view.cards[&key(1)].group.lead.status, Status::Done);
    assert_eq!(card(&pane).tile.badge(time), None, "no Done badge mid-run");

    // The last stage finishes: the ring closes and the Done badge pops in.
    agents[3].status = Status::Done;
    let list = Agents::new(agents.clone());
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let started = time;
    assert_eq!(card(&pane).tile.badge(time).map(|b| b.0), Some(Badge::Done));
    while time < started + MOVE.max(POP).max(TICK) {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!((card(&pane).tile.ring(time) - 1.0).abs() < 1e-6);
    assert_eq!(card(&pane).tile.badge(time), Some((Badge::Done, 1.0, 1.0)));
    assert!(!card(&pane).busy(time) && !pane.view.motion.teams[&key(1)].busy(time), "settled: no more redraws");
}

/// An open team, painted whole: every connector piece the layout gives (a stage's ├/└ off
/// the pipeline row among them) is on screen, in the connectors' color.
#[test]
fn an_open_pipeline_paints_its_stages_and_their_helpers_connectors() {
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    let agents = Agents::new(vec![
        agent(1, None),
        Agent { kind: AgentKind::Pipeline, ..agent(2, Some(1)) },
        agent(3, Some(2)),
        agent(4, Some(2)),
        agent(5, Some(4)),
        agent(6, Some(4)),
        agent(7, Some(2)),
    ]);
    let mut pane = AgentsPane::new();
    let theme = Theme::from_config(&crate::config::Config::default());
    let mut time = 0.0;
    let mut shapes = Vec::new();
    for i in 0..6 {
        if i == 1 {
            pane.expanded.insert(key(1), false);
        }
        time += 0.05;
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))), time: Some(time), ..Default::default() };
        let viewing = Viewing::default();
        shapes = ctx
            .run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let rect = ui.max_rect();
                    let args = PaintArgs { pane: 1, focused: true, c: &theme, agents: &agents, notes: &[], shown_tab: None, viewing: &viewing };
                    pane.paint(ui, ui.painter(), rect, args);
                });
            })
            .shapes;
    }
    let line = white_alpha(22);
    let stems: Vec<Rect> = shapes
        .iter()
        .filter_map(|c| match &c.shape {
            // (A tile's gloss shares the color; a connector is a thin stem.)
            egui::Shape::Rect(r) if r.fill == line && r.rect.width() < 3.0 => Some(r.rect),
            _ => None,
        })
        .collect();
    // Per row: the pipeline's ╷; stage ├; stage ├ and its ╷; the pipeline's line on past
    // the stage's helpers (│) beside their ├ and └; the last stage's └. Two columns, one a
    // level.
    assert_eq!(stems.len(), 9, "{stems:?}");
    let mut columns: Vec<f32> = stems.iter().map(|r| r.left()).collect();
    columns.sort_by(f32::total_cmp);
    columns.dedup();
    assert_eq!(columns.len(), 2, "{stems:?}");
    let on = |x: f32| stems.iter().filter(|r| r.left() == x).count();
    assert_eq!((on(columns[0]), on(columns[1])), (6, 3), "{stems:?}");
}
