//! A pipeline's steps: which stages are one step, and the order the steps go in.

use super::*;

/// A session name without the number `nex-host` gives a second agent of the same name, and
/// that number: `build-2` -> (`build`, 2).
pub fn numbered(name: &str) -> (&str, Option<u32>) {
    match name.rsplit_once('-') {
        Some((stem, n)) if !stem.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => (stem, n.parse().ok()),
        _ => (name, None),
    }
}

/// The step of a pipeline a stage's agent belongs to: its role, else its session name
/// (its name without one) without its number, so `build` and `build-2` are one step.
pub fn step_of(a: &Agent) -> &str {
    match a.team.role.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(role) => role,
        // Its name is its task while its title says one: then its kind.
        None => {
            numbered(match a.session.as_deref().filter(|s| !s.is_empty()) {
                Some(session) => session,
                None if a.task.is_none() => &a.name,
                None => a.kind.process(),
            })
            .0
        }
    }
}

/// A pipeline's `stages` (by status, as in [`Group::members`]) in the pipeline's order: the
/// steps in the order their first agent started, so a builder started after the merge
/// stage is still among the builders, and each step's agents in the order given.
pub(super) fn by_step(mut stages: Vec<&Arc<Agent>>) -> Vec<&Arc<Agent>> {
    let mut first: HashMap<&str, (u64, AgentKey)> = HashMap::new();
    for a in &stages {
        let at = (a.team.started, a.pane);
        first.entry(step_of(a)).and_modify(|f| *f = (*f).min(at)).or_insert(at);
    }
    stages.sort_by_key(|a| first[step_of(a)]);
    stages
}
