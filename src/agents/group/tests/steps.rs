//! A pipeline's steps: its stages in order.

use super::*;

/// A stage of pipeline `parent` named `name` (its role `role`, when it has one).
fn named(pane: u64, parent: u64, name: &str, role: Option<&str>, started: u64) -> Agent {
    let mut a = agent(pane, Status::Working, Some(parent), started);
    a.name = name.into();
    a.team.role = role.map(Into::into);
    a
}

#[test]
fn a_pipelines_steps_keep_their_order_whatever_their_agents_are_doing() {
    let stages = |a: &[Agent]| -> Vec<Vec<u64>> { board(a).pipelines[0].steps().iter().map(|s| s.iter().map(|a| num(a.pane)).collect()).collect() };
    let agents = vec![
        pipe(1, None, 0),
        named(2, 1, "plan", Some("plan"), 10),
        named(3, 1, "build", Some("build"), 20),
        named(4, 1, "merge", Some("merge"), 30),
        // A builder started after the merge stage is still among the builders.
        Agent { status: Status::Done, ..named(5, 1, "build-2", Some("build"), 40) },
        // Without a role, the session's name without its number says the step.
        named(6, 1, "build-3", None, 50),
    ];
    assert_eq!(stages(&agents), vec![vec![2], vec![5, 3, 6], vec![4]], "the builders by status");
    let g = &board(&agents).pipelines[0];
    assert_eq!(g.members.iter().map(|m| num(m.agent.pane)).collect::<Vec<_>>(), [5, 2, 3, 4, 6], "the list is by status");
    // Sub-agents of a stage aren't steps, and a plain agent has none.
    let mut more = agents.clone();
    more.push(sub(7, Status::Working, 3, 15));
    assert_eq!(stages(&more), vec![vec![2], vec![5, 3, 6], vec![4]]);
    assert!(groups(&more[..1]).iter().all(|g| g.steps().is_empty()));
    assert!(groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 1)])[0].steps().is_empty());
}

#[test]
fn a_stages_sub_agents_sit_under_it_not_among_the_steps() {
    let agents = vec![pipe(1, None, 0), stage(2, 1, 10), stage(3, 1, 20), sub(4, Status::Working, 2, 15), sub(5, Status::Working, 2, 16)];
    let g = groups(&agents);
    assert_eq!(shape(&g), vec![(1, Status::Working, vec![(2, 1), (4, 2), (5, 2), (3, 1)])]);
    let steps: Vec<u64> = g[0].steps().iter().flatten().map(|a| num(a.pane)).collect();
    assert_eq!(steps, [2, 3]);
}

/// Sub-agents aren't stages, even ones started right under the pipeline; the numbered
/// agents of a step (`build`, `build-2`, `build-3`) are one step, even when one started
/// after the next step's stage; a group that isn't a pipeline has no steps.
#[test]
fn steps_leave_out_sub_agents_and_gather_numbered_stages() {
    let agents = vec![
        pipe(1, None, 0),
        named(2, 1, "plan", None, 10),
        named(3, 1, "build", None, 20),
        named(4, 1, "merge", None, 30),
        named(5, 1, "build-2", None, 40),
        named(6, 1, "build-3", None, 50),
        sub(7, Status::Working, 3, 25),
        sub(8, Status::Working, 1, 35),
    ];
    let g = groups(&agents);
    assert_eq!(g.len(), 1);
    let steps: Vec<Vec<u64>> = g[0].steps().iter().map(|step| step.iter().map(|a| num(a.pane)).collect()).collect();
    assert_eq!(steps, [vec![2], vec![3, 5, 6], vec![4]]);

    let team = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10)]);
    assert!(team[0].is_team() && team[0].steps().is_empty());
}
