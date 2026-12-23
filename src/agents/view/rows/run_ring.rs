//! The run layer of an agent's badge: how the pipeline runs the agent started stand, shown as
//! a ring round its badge, and an orange centre when a stage of one needs you. Only an agent
//! outside any pipeline has one.

use crate::agents::group::{Board, Branch, Group};
use crate::agents::model::{AgentKind, Status};
use crate::agents::view::paint::text;
use crate::agents::view::rows::Badge;
use crate::agents::view::rows::describe::run_badge;

/// How the runs an agent started stand, as its badge shows them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RunLayer {
    /// A stage of one of them needs you: the badge's centre is orange.
    pub(super) needs_you: bool,
    /// The ring's status; `None` for the plain ring.
    pub(super) ring: Option<Badge>,
}

/// The layer of the agent `of` in `g`: its lead (`None`) or the member at an index.
pub(super) fn run_layer(board: &Board, g: &Group, branches: &[Branch], of: Option<usize>) -> RunLayer {
    let mut layer = RunLayer::default();
    let is_run = |i: usize| g.members[i].agent.kind == AgentKind::Pipeline;
    // A pipeline, or anything under one, keeps its own badge.
    if g.is_pipeline() || std::iter::successors(of, |&i| branches[i].parent).any(is_run) {
        return layer;
    }
    for (i, m) in g.members.iter().enumerate() {
        if !is_run(i) || branches[i].parent != of {
            continue;
        }
        let run = &m.agent;
        let Some(&status) = board.runs.get(&run.pane) else { continue };
        layer.needs_you |= status == Status::NeedsYou;
        let mut under = g.members[i + 1..].iter().take_while(|u| u.depth > m.depth);
        let ring = if status == Status::Working || under.any(|u| u.agent.status == Status::Working) {
            Some(Badge::Working)
        } else if text::in_review(run) > 0 {
            Some(Badge::InReview)
        } else if status == Status::Done {
            Some(run_badge(run, status))
        } else {
            None
        };
        layer.ring = [layer.ring, ring].into_iter().flatten().min_by_key(|&b| rank(b));
    }
    layer
}

/// Which of several runs' rings shows: the lowest.
fn rank(ring: Badge) -> u8 {
    match ring {
        Badge::Working => 0,
        Badge::InReview => 1,
        Badge::Failed => 2,
        _ => 3,
    }
}
