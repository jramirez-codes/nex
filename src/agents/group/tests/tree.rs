//! Branches of an open card's tree: each member's level and connector.

use super::*;

/// Each member's row as text, with its pane: two spaces a level, then `├`/`└` for its
/// connector or `·` for none.
fn tree(g: &Group) -> Vec<(u64, String)> {
    let glyph = |b: &Branch| {
        if !b.linked {
            '·'
        } else if b.last {
            '└'
        } else {
            '├'
        }
    };
    g.members.iter().zip(g.branches()).map(|(m, b)| (num(m.agent.pane), format!("{}{}", "  ".repeat(b.level), glyph(&b)))).collect()
}

fn want(rows: &[(u64, &str)]) -> Vec<(u64, String)> {
    rows.iter().map(|&(p, s)| (p, s.to_string())).collect()
}

fn panes_of_members(g: &Group) -> Vec<u64> {
    g.members.iter().map(|m| num(m.agent.pane)).collect()
}

#[test]
fn a_pipelines_stages_and_their_sub_agents_hang_off_their_parent() {
    let agents = vec![pipe(1, None, 0), stage(2, 1, 10), stage(3, 1, 20), sub(4, Status::Working, 2, 15), sub(5, Status::Working, 2, 16)];
    let g = groups(&agents);
    assert_eq!(tree(&g[0]), want(&[(2, "  ├"), (4, "    ├"), (5, "    └"), (3, "  └")]));
    assert_eq!(g[0].branches()[1].parent, Some(0));
}

#[test]
fn a_pipeline_an_agent_ran_sits_at_its_level_and_one_a_stage_ran_hangs_off_it() {
    // A lead with a plain helper, a sub-agent, and a pipeline whose build stage runs a
    // pipeline of its own (with a stage that spawned a helper) and a sub-agent.
    let agents = vec![
        agent(1, Status::Idle, None, 0),
        agent(2, Status::Idle, Some(1), 10),
        pipe(3, Some(1), 20),
        stage(4, 3, 30),
        pipe(5, Some(4), 40),
        stage(6, 5, 50),
        agent(7, Status::Idle, Some(6), 60),
        stage(8, 5, 70),
        sub(9, Status::Idle, 4, 80),
        stage(10, 3, 90),
        sub(11, Status::Idle, 1, 100),
    ];
    let g = groups(&agents);
    assert_eq!(g.len(), 1);
    // The lead's helpers first, each on a connector (its `nex-host` helper and its
    // sub-agent), then its pipeline, flush with no connector as on main, its stages
    // hanging off it, and the pipeline a stage ran and the helper its stage spawned
    // hanging off that stage.
    let rows =
        [(2, "  ├"), (11, "  └"), (3, "·"), (4, "  ├"), (5, "    ├"), (6, "      ├"), (7, "        └"), (8, "      └"), (9, "    └"), (10, "  └")];
    assert_eq!(tree(&g[0]), want(&rows));
}

#[test]
fn what_a_stage_spawned_hangs_off_it_at_every_depth() {
    // The feature pipeline an agent ran: build-2 spawned part-1 and part-2 with
    // `nex-host spawn`, and part-1 a helper with one of its own (three levels under
    // the stage).
    let agents = vec![
        agent(1, Status::Idle, None, 0),
        pipe(2, Some(1), 10),
        stage(3, 2, 20),
        stage(4, 2, 30),
        agent(5, Status::Idle, Some(4), 40),
        agent(6, Status::Idle, Some(4), 50),
        agent(7, Status::Idle, Some(5), 60),
        agent(8, Status::Idle, Some(7), 70),
        stage(9, 2, 80),
    ];
    let g = groups(&agents);
    let rows = [(2, "·"), (3, "  ├"), (4, "  ├"), (5, "    ├"), (7, "      └"), (8, "        └"), (6, "    └"), (9, "  └")];
    assert_eq!(tree(&g[0]), want(&rows));
    let b = g[0].branches();
    let at = |pane| g[0].members.iter().position(|m| m.agent.pane == key(pane)).unwrap();
    assert_eq!((b[at(5)].parent, b[at(6)].parent, b[at(8)].parent), (Some(at(4)), Some(at(4)), Some(at(7))));
    // The same on the pipeline's own card.
    let g = groups(&agents[1..]);
    assert_eq!(tree(&g[0]), want(&rows[1..]));
}

#[test]
fn nex_host_helpers_hang_off_what_started_them_by_a_connector() {
    let agents = vec![
        agent(1, Status::Idle, None, 0),
        agent(2, Status::Idle, Some(1), 10),
        agent(3, Status::Idle, Some(2), 20),
        agent(4, Status::Idle, Some(3), 30),
        agent(5, Status::Idle, Some(3), 40),
        sub(6, Status::Idle, 2, 50),
    ];
    let g = groups(&agents);
    assert_eq!(tree(&g[0]), want(&[(2, "  └"), (3, "    ├"), (4, "      ├"), (5, "      └"), (6, "    └")]));
    // A pipeline a helper ran sits at the helper's level, its stage hanging off it.
    let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), pipe(3, Some(2), 20), stage(4, 3, 30)]);
    assert_eq!(tree(&g[0]), want(&[(2, "  └"), (3, "  ·"), (4, "    └")]));
}

#[test]
fn an_agents_helper_comes_first_on_a_connector_then_its_run_with_none() {
    // The run started first and is at work; the helper still comes first.
    let agents = vec![agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), stage(3, 2, 20), agent(4, Status::Idle, Some(1), 30)];
    let g = groups(&agents);
    assert_eq!(g.len(), 1);
    assert_eq!(tree(&g[0]), want(&[(4, "  └"), (2, "·"), (3, "  └")]));
    let b = g[0].branches();
    let at = |pane| g[0].members.iter().position(|m| m.agent.pane == key(pane)).unwrap();
    // The helper hangs off the agent; the run doesn't; its stage hangs off the run.
    assert_eq!((b[at(4)].parent, b[at(4)].linked, b[at(4)].level), (None, true, 1));
    assert_eq!((b[at(2)].parent, b[at(2)].linked, b[at(2)].level), (None, false, 0));
    assert_eq!((b[at(3)].parent, b[at(3)].linked, b[at(3)].level), (Some(at(2)), true, 1));
    // On its own, a single agent's card has no tree.
    assert!(groups(&agents[..1])[0].branches().is_empty());
}

/// A lone agent with two helpers: both a level in, on connectors off the card's lead (no
/// parent member), the first with more to come after it, the second ending the line.
#[test]
fn two_helpers_of_a_lone_agent_are_linked_and_only_the_second_is_last() {
    let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), agent(3, Status::Idle, Some(1), 20)]);
    assert_eq!(g.len(), 1);
    let b = g[0].branches();
    assert_eq!(b.len(), 2);
    assert_eq!((b[0].level, b[0].linked, b[0].last, b[0].parent), (1, true, false, None));
    assert_eq!((b[1].level, b[1].linked, b[1].last, b[1].parent), (1, true, true, None));
}

/// A pipeline an agent ran, with none above it, sits at the agent's level on no connector;
/// its stages hang off it a level deeper.
#[test]
fn a_pipeline_an_agent_ran_is_not_linked_and_its_stages_are_one_level_deeper() {
    let g = groups(&[agent(1, Status::Idle, None, 0), pipe(2, Some(1), 10), stage(3, 2, 20), stage(4, 2, 30)]);
    assert_eq!(g.len(), 1);
    assert_eq!(panes_of_members(&g[0]), [2, 3, 4]);
    let b = g[0].branches();
    assert_eq!((b[0].level, b[0].linked, b[0].parent), (0, false, None), "the pipeline: at its agent's level, no connector");
    assert_eq!((b[1].level, b[1].linked, b[1].last, b[1].parent), (1, true, false, Some(0)));
    assert_eq!((b[2].level, b[2].linked, b[2].last, b[2].parent), (1, true, true, Some(0)));
}

/// A helper of a helper is a level further in and ends its own line; what hangs off it
/// doesn't change whether the outer helper is the last one: only a later sibling does.
#[test]
fn a_helpers_helper_is_a_level_deeper_and_leaves_the_outer_last_alone() {
    // Helper 2 has a helper (3) of its own and a later sibling (4).
    let g = groups(&[
        agent(1, Status::Idle, None, 0),
        agent(2, Status::Idle, Some(1), 10),
        agent(3, Status::Idle, Some(2), 20),
        agent(4, Status::Idle, Some(1), 30),
    ]);
    assert_eq!(panes_of_members(&g[0]), [2, 3, 4]);
    let b = g[0].branches();
    assert_eq!((b[1].level, b[1].linked, b[1].last, b[1].parent), (2, true, true, Some(0)));
    assert!(!b[0].last, "helper 4 comes after helper 2");
    assert!(b[2].last);
    // Without the later sibling, helper 2 is last, however deep its own helper goes.
    let g = groups(&[agent(1, Status::Idle, None, 0), agent(2, Status::Idle, Some(1), 10), agent(3, Status::Idle, Some(2), 20)]);
    let b = g[0].branches();
    assert_eq!((b[0].level, b[0].last), (1, true));
    assert_eq!((b[1].level, b[1].last), (2, true));
}
