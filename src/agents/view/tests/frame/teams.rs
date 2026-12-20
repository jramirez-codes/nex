//! Whole frames: teams, their members and the nested runs and helpers drawn under agents.

use super::*;

#[test]
fn a_closed_teams_members_arent_stops_and_an_open_teams_are() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert_eq!(stops(&pane), [1, 9]);
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(stops(&pane), [1, 2, 3, 9]);
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(pane.selected, Some(key(2)));
}

#[test]
fn space_opens_and_closes_a_team_and_closing_moves_a_members_selection_to_the_top_row() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.expanded.contains(&key(1)) && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 2, 3, 9]);

    pane.selected = Some(key(3));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.expanded.is_empty());
    assert_eq!(pane.selected, Some(key(1)), "the member's selection went up to its team's top row");
    assert_eq!(stops(&pane), [1, 9]);
    // Space on a row with no team jumps to it.
    pane.selected = Some(key(9));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(9))]);
}

#[test]
fn space_on_a_sub_agents_row_jumps_to_its_tab_and_leaves_the_team_open() {
    use crate::agents::model::sub_key;
    let ctx = context(false);
    let (first, second) = (sub_key(key(1), "s1"), sub_key(key(1), "s2"));
    let subs = [(first, "Explore", 10), (second, "Plan", 20)].map(|(k, kind, started)| Agent { pane: k, ..sub(2, Some(kind), started) });
    let agents = Agents::new(vec![agent(1, None), subs[0].clone(), subs[1].clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    settle(&ctx, &mut pane, &agents, &mut time);
    assert_eq!(pane.targets.len(), 3);
    pane.selected = Some(first);
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(first)]);
    assert!(pane.expanded.contains(&key(1)));
    // Clicking its row asks for it too.
    pane.requests.clear();
    let at = pane.targets.iter().find(|(t, _)| *t == Target::Row(second)).unwrap().1.left_top() + Vec2::new(120.0, 15.0);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![Request::Focus(second)]);
}

#[test]
fn a_member_coming_on_screen_opens_its_team_and_closing_it_keeps_it_closed_while_looking() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.expanded.is_empty());
    let on = Viewing { panes: vec![2], primary: Some(2), pinned: vec![] };
    frame_viewing(&ctx, &mut pane, &agents, &mut time, vec![], &on);
    assert!(pane.expanded.contains(&key(1)), "its row is there to see");
    assert_eq!(stops(&pane), [1, 2]);
    pane.toggle_team(key(1));
    for _ in 0..3 {
        frame_viewing(&ctx, &mut pane, &agents, &mut time, vec![], &on);
    }
    assert!(pane.expanded.is_empty(), "still looking: it stays closed");
}

#[test]
fn opening_a_team_slides_its_members_out_from_under_its_top_row_and_closing_slides_them_back() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let top = drawn_y(&pane, time, 1);
    let below = drawn_y(&pane, time, 9);
    pane.toggle_team(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let member = pane.view.motion.rows.get(&key(2)).unwrap();
    assert_eq!((member.y(time - 0.05), member.opacity(time - 0.05)), (top, 0.0), "starts under the top row, unseen");
    assert!(pane.view.motion.teams.get(time, &key(1)) < 1.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(
        drawn_y(&pane, time, 9) > below && drawn_y(&pane, time, 9) < pane.view.motion.rows.get(&key(9)).unwrap().target_y(),
        "the rows below glide down"
    );
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.teams.get(time, &key(1)), 1.0, "the chevron has turned");

    pane.toggle_team(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let member = pane.view.motion.rows.get(&key(2)).unwrap();
    assert!(member.leaving && member.target_y() == top, "slides back under the top row");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none());
    assert_eq!(drawn_y(&pane, time, 9), below);
}

#[test]
fn a_pipeline_whose_stage_changes_state_stays_where_it_was() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let stage = |status| {
        let mut s = with_status(helper(2, "build", Some("build"), 5), status);
        s.team.parent = Some(key(1));
        s
    };
    let mut older = pipeline(3, Status::Working);
    older.team.started = 1;
    let mut newer = pipeline(1, Status::Working);
    newer.team.started = 9;
    let list = Agents::new(vec![older.clone(), newer.clone(), stage(Status::Working), agent(7, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let before: Vec<f32> = [1, 3, 7].iter().map(|k| drawn_y(&pane, time, *k)).collect();
    // The stage needs you: the pipeline is Needs you, and still in Pipelines.
    let list = Agents::new(vec![older, newer, stage(Status::NeedsYou), agent(7, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(!pane.view.motion.busy(time), "nothing moves");
    let after: Vec<f32> = [1, 3, 7].iter().map(|k| drawn_y(&pane, time, *k)).collect();
    assert_eq!(before, after);
    assert_eq!(stops(&pane), [1, 3, 7]);
}

#[test]
fn a_selection_that_is_gone_moves_to_its_teams_top_row_or_the_first_row() {
    let ctx = context(false);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    pane.expanded.insert(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    pane.selected = Some(key(2));
    // The helper is gone: the team broke up, so there's no top row to go to.
    let list = Agents::new(vec![agent(1, None), agent(9, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert_eq!(pane.selected, Some(key(1)), "the first row");
    assert!(pane.expanded.is_empty(), "no longer a team: it closes");
}

/// The tile of a run nested under the agent that started it moves while a stage works,
/// drawn by the whole pane (its badge from the run, its phase from the clock).
#[test]
fn a_nested_runs_tile_moves_in_the_pane_while_its_stage_works() {
    let ctx = context(true);
    let mut run = pipeline(2, Status::Idle);
    run.team.parent = Some(key(1));
    let mut stage = with_status(agent(5, None), Status::Working);
    stage.team.parent = Some(key(2));
    let list = Agents::new(vec![agent(1, None), run, stage]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let tile = |pane: &AgentsPane| {
        let l = laid(pane);
        let at = l.rows.find(key(2)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("the run is shown");
        at.avatar.translate(row_rect(pane, 2).min - at.rect.min).shrink(2.0)
    };
    let drawn = |shapes: &[egui::epaint::ClippedShape], inside: Rect| {
        fn walk(s: &egui::Shape, inside: Rect, out: &mut Vec<String>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, inside, out)),
                egui::Shape::Circle(c) if inside.contains(c.center) => out.push(format!("{c:?}")),
                // The pipeline glyph's blocks (the tile's own rects reach past `inside`).
                egui::Shape::Rect(r) if inside.contains_rect(r.rect) => out.push(format!("{r:?}")),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, inside, &mut out));
        out
    };
    let a = drawn(&frame_wide(&ctx, &mut pane, &list, &mut time, 600.0), tile(&pane));
    time += 0.7;
    let b = drawn(&frame_wide(&ctx, &mut pane, &list, &mut time, 600.0), tile(&pane));
    assert!(!a.is_empty());
    assert_ne!(a, b, "it moves");
}

/// A helper `nex-host spawn` started from an agent on an ssh host is drawn in its parent's
/// card, under it, with the connector between them, whatever their statuses (Done and Idle
/// too).
#[test]
fn a_remote_agents_nex_host_child_is_drawn_under_it_on_a_connector() {
    use crate::agents::model::remote_key;
    let remote = |session: &str, status: Status| {
        let mut a = with_status(agent(1, None), status);
        a.pane = remote_key("devbox", session);
        a.source = Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: session.into(),
            pane: None,
            asleep: false,
        };
        a
    };
    let (parent_key, child_key) = (remote_key("devbox", "a1b2c3d4"), remote_key("devbox", "e5f6a7b8"));
    for (parent_status, child_status) in
        [(Status::Idle, Status::Working), (Status::Done, Status::Idle), (Status::Idle, Status::Done), (Status::Idle, Status::Idle)]
    {
        let parent = remote("a1b2c3d4", parent_status);
        let mut child = remote("e5f6a7b8", child_status);
        child.team.parent = Some(parent_key);
        child.team.role = Some("demo-helper".into());
        let list = Agents::new(vec![parent, child]);
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
        pane.toggle_team(parent_key);
        frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
        let l = laid(&pane);
        let row = |k| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == k).unwrap_or_else(|| panic!("{k:?} shown"));
        let (top, under) = (row(parent_key), row(child_key));
        assert_eq!(l.rows.rows[under.row].parent, Some(top.row), "{parent_status:?}/{child_status:?}: in its card, under it");
        assert!(under.rect.top() >= top.rect.bottom() && under.level == 1);
        // Its connector: an arm to it, and the line from its parent down to it.
        let arm = l.layout.slots.iter().find(|(r, _)| r.width() > 0.0 && r.top() == under.rect.top()).expect("an arm to it").0;
        assert_eq!(arm.center().y, under.avatar.center().y);
        assert!(l.layout.slots.iter().any(|(r, _)| r.width() <= 0.0 && r.top() < under.rect.top()), "the line down to it");
        // And they're drawn: line segments left of its avatar, at its arm.
        let on_screen =
            pane.targets.iter().find(|(t, _)| *t == Target::Row(child_key)).expect("a stop").1.translate(Vec2::new(0.0, 6.0 - pane.scroll.pos));
        let off = on_screen.min - under.rect.min;
        let arm = arm.translate(off);
        let mut drawn = 0;
        fn walk(s: &egui::Shape, arm: Rect, n: &mut usize) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, arm, n)),
                egui::Shape::LineSegment { points, .. } if points.iter().any(|p| arm.expand(2.0).contains(*p)) => *n += 1,
                egui::Shape::Path(p) if p.points.iter().any(|q| arm.expand(2.0).contains(*q)) => *n += 1,
                egui::Shape::Rect(r) if r.fill == crate::agents::view::paint::BRANCH_INK && r.rect.intersects(arm.expand(2.0)) => *n += 1,
                _ => {}
            }
        }
        shapes.iter().for_each(|s| walk(&s.shape, arm, &mut drawn));
        assert!(drawn > 0, "{parent_status:?}/{child_status:?}: the connector is drawn at {arm:?}");
    }
}

/// An agent's card with a `nex-host spawn` helper and a run it started (and the run's stage):
/// the helper first, hanging off the agent's tile by a connector; then the run at the agent's
/// level with no connector to it, as on main; its stage hanging off the run's tile. The
/// connectors are in a color that shows on the card's glass.
#[test]
fn helpers_hang_off_the_agent_and_stages_off_the_run_but_the_run_has_no_connector() {
    use crate::agents::view::paint::BRANCH_INK;
    assert!(BRANCH_INK.a() >= 100, "plainly visible: {BRANCH_INK:?}");
    let mut run = pipeline(2, Status::Idle);
    run.team.parent = Some(key(1));
    run.team.started = 2;
    let mut stage = agent(3, Some(2));
    stage.session = Some("build".into());
    let mut spawned = helper(4, "demo-helper", Some("demo-helper"), 4);
    spawned.status = Status::Done;
    let list = Agents::new(vec![agent(1, None), run, stage, spawned]);
    let ctx = context(false);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let l = laid(&pane);
    let placed = |n: u64| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap_or_else(|| panic!("a{n} shown"));
    let off = row_rect(&pane, 1).min - placed(1).rect.min;
    let mut inked: Vec<Rect> = Vec::new();
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.fill == BRANCH_INK => out.push(r.rect),
            egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(BRANCH_INK) => out.push(Rect::from_points(&p.points)),
            _ => {}
        }
    }
    shapes.iter().for_each(|s| walk(&s.shape, &mut inked));
    // The helper, then the run, then its stage.
    let order: Vec<u64> = l.layout.rows.iter().map(|p| num(l.rows.rows[p.row].key())).collect();
    assert_eq!(order, [1, 4, 2, 3]);
    // No arm to the run: it sits at the agent's level.
    let run = placed(2);
    assert_eq!(run.level, 0);
    assert!(
        !l.layout.slots.iter().any(|(r, _)| r.width() > 0.0 && (r.center().y - run.avatar.center().y).abs() < 1.0),
        "no connector to the run: {:?}",
        l.layout.slots
    );
    for (child, parent, level) in [(4, 1, 1), (3, 2, 1)] {
        let (c, p) = (placed(child), placed(parent));
        assert_eq!(c.level, level, "a{child}");
        // Its arm: from its parent's tile's column to just short of its own tile.
        let arm = l
            .layout
            .slots
            .iter()
            .find(|(r, _)| r.width() > 0.0 && (r.center().y - c.avatar.center().y).abs() < 1.0)
            .unwrap_or_else(|| panic!("a{child}: an arm"))
            .0;
        assert!((arm.left() - p.avatar.center().x).abs() < 1.5, "a{child}: from a{parent}'s tile: {arm:?} {:?}", p.avatar);
        assert!(arm.right() <= c.avatar.left() && arm.right() > c.avatar.left() - 8.0, "a{child}: up to its tile");
        // The line down to it starts under its parent's tile.
        let top = l.layout.slots.iter().filter(|(r, _)| (r.left() - arm.left()).abs() < 0.5).map(|(r, _)| r.top()).fold(f32::INFINITY, f32::min);
        assert!(top >= p.avatar.bottom() - 0.5 && top <= p.avatar.bottom() + 6.0, "a{child}: the line starts under a{parent}'s tile ({top})");
        // And it's drawn.
        let on_screen = arm.translate(off).expand(1.5);
        assert!(inked.iter().any(|r| r.intersects(on_screen)), "a{child}: drawn at {on_screen:?}");
    }
}
