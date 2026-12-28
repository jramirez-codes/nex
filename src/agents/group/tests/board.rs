//! The board and the teams: their order, the sections, who is in which team, and status.

use super::*;

fn panes(groups: &[Arc<Group>]) -> Vec<u64> {
    groups.iter().map(|g| num(g.key())).collect()
}

#[test]
fn helpers_go_under_their_lead_in_the_order_they_started() {
    let agents = vec![
        agent(1, Status::Idle, None, 0),
        agent(2, Status::Idle, Some(1), 20),
        agent(3, Status::Idle, Some(1), 10),
        agent(4, Status::Idle, Some(3), 30),
        agent(5, Status::Idle, None, 0),
    ];
    assert_eq!(shape(&groups(&agents)), vec![(1, Status::Idle, vec![(3, 1), (4, 2), (2, 1)]), (5, Status::Idle, vec![])]);
    let g = &groups(&agents)[0];
    assert!(g.is_team() && !g.is_pipeline());
    assert_eq!(g.direct().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), vec![3, 2]);
}

#[test]
fn helpers_are_ordered_by_status_then_by_start() {
    let lead = agent(1, Status::Idle, None, 0);
    let helpers = |second: Status| {
        vec![
            lead.clone(),
            agent(2, Status::Working, Some(1), 10),
            agent(3, second, Some(1), 20),
            agent(4, Status::Idle, Some(1), 5),
            agent(5, Status::Working, Some(1), 30),
            // 3's own helpers stay under it, sorted among themselves.
            agent(6, Status::Idle, Some(3), 40),
            agent(7, Status::NeedsYou, Some(3), 50),
        ]
    };
    let order = |agents: &[Agent]| groups(agents)[0].members.iter().map(|m| (num(m.agent.pane), m.depth)).collect::<Vec<_>>();
    assert_eq!(order(&helpers(Status::Working)), [(2, 1), (3, 1), (7, 2), (6, 2), (5, 1), (4, 1)], "working ones in start order, idle last");
    // 3 finishes: above the ones still working, its helpers with it.
    assert_eq!(order(&helpers(Status::Done)), [(3, 1), (7, 2), (6, 2), (2, 1), (5, 1), (4, 1)]);
    assert_eq!(order(&helpers(Status::NeedsYou))[0], (3, 1));
    assert_eq!(order(&helpers(Status::Idle)), [(2, 1), (5, 1), (4, 1), (3, 1), (7, 2), (6, 2)]);
    // The card itself is where its most urgent member puts it, as before.
    assert_eq!(groups(&helpers(Status::Done))[0].lead.status, Status::NeedsYou);
}

/// An agent that started a run is listed once, in Pipelines, its run nested under it
/// (agent, run, stages), as main had it; its card says its own status, not its run's.
#[test]
fn a_pipeline_an_agent_started_is_nested_under_it_in_pipelines() {
    let mut agents = vec![agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), stage(3, 2, 20), agent(4, Status::Working, Some(1), 5)];
    agents[2].status = Status::NeedsYou;
    let b = board(&agents);
    assert_eq!(panes(&b.pipelines), [1]);
    let (_, _, members) = &shape(&b.pipelines)[0];
    assert!(members.contains(&(2, 1)) && members.contains(&(3, 2)) && members.contains(&(4, 1)), "{members:?}");
    assert_eq!(b.pipelines[0].lead.status, Status::Working, "its own team's (its helper's), not its run's Needs you");
    assert_eq!(b.origins[&key(2)], Origin::Agent { pane: key(1), name: "a1".into() });
    assert!(b.sections.is_empty(), "not listed again by its status");
}

#[test]
fn a_pipeline_nobody_listed_started_is_from_a_shell() {
    let b = board(&[pipe(2, Some(77), 10), pipe(3, None, 20), pipe(4, Some(4), 30)]);
    assert!(b.origins.values().all(|o| *o == Origin::Shell), "{:?}", b.origins);
    assert_eq!(panes(&b.pipelines).len(), 3, "each its own card");
    assert!(b.sections.is_empty());
}

#[test]
fn a_pipeline_a_stage_started_is_a_pipeline_of_its_own() {
    let b = board(&[pipe(1, None, 0), stage(2, 1, 10), pipe(3, Some(2), 20), stage(4, 3, 30)]);
    assert_eq!(shape(&b.pipelines), vec![(1, Status::Idle, vec![(2, 1), (3, 2), (4, 3)])], "nested under its stage");
    assert_eq!(b.origins[&key(3)], Origin::Agent { pane: key(2), name: "a2".into() });
    assert!(b.sections.is_empty());
}

#[test]
fn pipelines_are_newest_first_and_stay_put_when_their_status_changes() {
    let mut agents = vec![pipe(1, None, 10), pipe(2, None, 30), pipe(3, None, 20), pipe(4, None, 30)];
    assert_eq!(panes(&board(&agents).pipelines), [2, 4, 3, 1]);
    agents[0].status = Status::NeedsYou;
    agents[1].status = Status::Done;
    assert_eq!(panes(&board(&agents).pipelines), [2, 4, 3, 1]);
}

#[test]
fn an_agent_with_runs_is_placed_by_its_newest_run() {
    let b = board(&[agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), pipe(3, Some(1), 30), pipe(5, None, 20)]);
    assert_eq!(panes(&b.pipelines), [1, 5]);
}

#[test]
fn sections_are_by_status_and_ordered_by_name_whatever_the_tab() {
    let at = |pane, status, tab: Option<usize>| Agent { tab, ..agent(pane, status, None, 0) };
    let agents = vec![
        at(1, Status::Done, Some(0)),
        at(2, Status::Idle, None),
        at(3, Status::Idle, Some(2)),
        at(4, Status::NeedsYou, Some(1)),
        at(5, Status::Idle, Some(2)),
        at(6, Status::Idle, Some(1)),
    ];
    let b = board(&agents);
    let got: Vec<(Status, Vec<u64>)> = b.sections.iter().map(|(s, g)| (*s, panes(g))).collect();
    assert_eq!(got, vec![(Status::NeedsYou, vec![4]), (Status::Done, vec![1]), (Status::Idle, vec![2, 3, 5, 6])], "no Working section; Idle last");
    assert!(board(&[]).sections.is_empty() && board(&[]).pipelines.is_empty());
}

#[test]
fn a_team_takes_its_most_urgent_members_status_and_sorts_by_it() {
    let agents = vec![agent(9, Status::Working, None, 0), agent(1, Status::Idle, None, 0), agent(2, Status::NeedsYou, Some(1), 0)];
    let g = groups(&agents);
    assert_eq!(shape(&g), vec![(1, Status::NeedsYou, vec![(2, 1)]), (9, Status::Working, vec![])]);
}

#[test]
fn a_pipelines_status_is_its_stages() {
    let mut pipe = agent(1, Status::Working, None, 0);
    pipe.kind = AgentKind::Pipeline;
    let g = groups(&[pipe.clone(), agent(2, Status::Idle, Some(1), 0)]);
    assert_eq!(g[0].lead.status, Status::Idle, "not the runner printing");
    assert!(g[0].is_pipeline());
    assert_eq!(groups(&[pipe])[0].lead.status, Status::Working, "on its own it's its own");
}

#[test]
fn sub_agents_are_in_their_agents_card() {
    let agents = vec![agent(1, Status::Idle, None, 0), sub(2, Status::Working, 1, 10), sub(3, Status::Done, 1, 20)];
    let g = groups(&agents);
    assert_eq!(shape(&g), vec![(1, Status::Working, vec![(3, 1), (2, 1)])], "a background sub-agent keeps its agent working");

    // One that finished doesn't make its agent's card done.
    let g = groups(&[agent(1, Status::Working, None, 0), sub(3, Status::Done, 1, 20)]);
    assert_eq!(g[0].lead.status, Status::Working);
    let g = groups(&[agent(1, Status::Idle, None, 0), sub(3, Status::Done, 1, 20), agent(4, Status::Idle, Some(1), 5)]);
    assert_eq!(g[0].lead.status, Status::Idle);
}

#[test]
fn helpers_whose_lead_is_gone_and_loops_stand_alone() {
    let agents = vec![agent(2, Status::Idle, Some(77), 0), agent(3, Status::Idle, Some(4), 0), agent(4, Status::Idle, Some(3), 0)];
    let g = groups(&agents);
    assert_eq!(g.len(), 2, "{:?}", shape(&g));
    assert_eq!(g[0].key(), key(2));
    assert!(!g[0].is_team());
    assert_eq!(g[1].members.len(), 1, "the loop is broken once, not dropped");
}
