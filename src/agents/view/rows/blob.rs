//! Which rows' badges are the liquid blob: an agent's, while a pipeline run it started goes on.

use crate::agents::group::{Board, Branch, Group};
use crate::agents::model::{Agent, AgentKind, Status};
use crate::agents::view::rows::describe::run_end;

/// For `of` (the lead, `None`, or a member's index in `g`): how many agents are at work under
/// it, in the runs it started and its own sub-agents, while one of those runs goes on: until its
/// title says it ended, also while all its stages are idle or need you (its runner is itself
/// idle then); with no title yet, while it or a stage works. `None` with no run going on, and on
/// a pipeline or anything inside one. `branches` are `g`'s.
pub(super) fn blob(board: &Board, g: &Group, branches: &[Branch], of: Option<usize>) -> Option<usize> {
    let is_run = |i: usize| g.members[i].agent.kind == AgentKind::Pipeline;
    // A pipeline, or anything under one, keeps its own badge.
    if g.is_pipeline() || std::iter::successors(of, |&i| branches[i].parent).any(is_run) {
        return None;
    }
    let working = |a: &Agent| a.kind != AgentKind::Pipeline && a.status == Status::Working;
    let (mut runs, mut active) = (false, 0);
    for (i, m) in g.members.iter().enumerate().filter(|&(i, _)| branches[i].parent == of) {
        if is_run(i) {
            let under = || g.members[i + 1..].iter().take_while(|u| u.depth > m.depth);
            runs |= match &m.agent.task {
                Some(_) => run_end(&m.agent).is_none(),
                None => board.runs.get(&m.agent.pane) == Some(&Status::Working) || under().any(|u| u.agent.status == Status::Working),
            };
            active += under().filter(|u| working(&u.agent)).count();
        } else if m.agent.team.sub && working(&m.agent) {
            active += 1;
        }
    }
    runs.then_some(active)
}
