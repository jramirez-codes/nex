//! Which rows' badges are the liquid blob: an agent's, while a pipeline run it started works.

use crate::agents::group::{Board, Branch, Group};
use crate::agents::model::{Agent, AgentKind, Status};

/// For `of` (the lead, `None`, or a member's index in `g`): how many agents are at work under
/// it, in the runs it started and its own sub-agents, while one of those runs works. `None`
/// with no run at work, and on a pipeline or anything inside one. `branches` are `g`'s.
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
            runs |= board.runs.get(&m.agent.pane) == Some(&Status::Working) || under().any(|u| u.agent.status == Status::Working);
            active += under().filter(|u| working(&u.agent)).count();
        } else if m.agent.team.sub && working(&m.agent) {
            active += 1;
        }
    }
    runs.then_some(active)
}
