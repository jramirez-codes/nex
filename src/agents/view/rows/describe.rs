//! What a row says: its names and task, its badge, a pipeline's step bar, the meta line,
//! and the header's counts.

use std::collections::HashSet;
use std::sync::Arc;

use crate::agents::group::{Group, Origin, step_of};
use crate::agents::model::{Agent, AgentKey, AgentKind, Source, Status};
use crate::agents::view::paint::text;
use crate::agents::view::rows::{Badge, Meta, StepGroup};

/// A folder on an ssh host as `~/…` when it is under a home folder there (`/home/<user>/`,
/// `/Users/<user>/`, `/root/`): this machine's home says nothing about the host's. Else the
/// path as it is.
pub(in crate::agents::view) fn host_tilde(dir: &std::path::Path) -> String {
    let path = dir.to_string_lossy();
    let rest = path
        .strip_prefix("/root")
        .or_else(|| ["/home/", "/Users/"].iter().find_map(|h| path.strip_prefix(h)).and_then(|p| p.find('/').map(|i| &p[i..]).or(Some(""))));
    match rest {
        Some("") => "~".to_string(),
        Some(r) if r.starts_with('/') => format!("~{r}"),
        _ => path.into_owned(),
    }
}

/// A pipeline's own badge: how its run stands now. One of its stages needing you, else one at
/// work, wins over the team's status, whose unseen Done (a stage that finished) would
/// otherwise show a check while the others still work.
pub(super) fn pipeline_badge(g: &Group) -> Badge {
    run_badge(&g.lead, g.run_status())
}

/// A run's badge, `status` being how it stands: once it has finished, a check if all its
/// work was approved, a red cross if not.
pub(super) fn run_badge(pipeline: &Agent, status: Status) -> Badge {
    match (status, run_end(pipeline)) {
        (Status::Idle | Status::Done, Some(end)) => {
            if end.ok {
                Badge::Done
            } else {
                Badge::Failed
            }
        }
        _ => badge_of(status),
    }
}

/// How `pipeline`'s run ended, as its title says; `None` while it runs, or with no title to go by.
pub(super) fn run_end(pipeline: &Agent) -> Option<text::Finish> {
    pipeline.task.as_deref().and_then(|t| text::finish(nex_host::proto::split_pipeline_title(t).1))
}

/// How `status` shows.
pub(super) fn badge_of(status: Status) -> Badge {
    match status {
        Status::Working => Badge::Working,
        Status::NeedsYou => Badge::NeedsYou,
        Status::Done => Badge::Done,
        Status::Idle => Badge::Idle,
    }
}

/// What a team's top row says on its first two lines: its name, whatever its status (an
/// agent asleep or idle has its whole name there, as one at work does), and its task; one
/// with no task (asleep, its title gone, or idle at a bare prompt) its name on the second
/// line too, where an awake one's task is.
pub(super) fn top_lines(a: &Agent) -> (String, Option<String>) {
    if a.kind == AgentKind::Pipeline {
        return (a.name.clone(), text::task(a));
    }
    distinct(full_title(a), text::task(a))
}

/// Line 1 and line 2 (`title`, `task`), the task only when it says something the title
/// doesn't: none when it's the title again or the start of it, and a title that's the start
/// of the task cut short (as `nex-host` shortens a name) gives way to the whole task.
pub(super) fn distinct(title: String, task: Option<String>) -> (String, Option<String>) {
    let Some(task) = task else { return (title, None) };
    let norm = |s: &str| s.trim().trim_end_matches('\u{2026}').trim().to_lowercase();
    let (t, k) = (norm(&title), norm(&task));
    if t.starts_with(&k) {
        return (title, None);
    }
    if t.chars().count() >= 8 && k.starts_with(&t) {
        return (task, None);
    }
    (title, Some(task))
}

/// An agent's whole title, as `nex-host ls` gives it: what it's called, then its role in
/// brackets when that says something more (`Hello Agent (dev)`), never shortened.
pub(super) fn full_title(a: &Agent) -> String {
    let label = a.label();
    match a.team.role.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        Some(role) if role != label && !label.ends_with(&format!("({role})")) => format!("{label} ({role})"),
        _ => label,
    }
}

/// A pipeline's stage's badge: its status's, except for the stages in review (`reviewing`).
pub(super) fn stage_badge(a: &Agent, reviewing: &HashSet<AgentKey>) -> Badge {
    if reviewing.contains(&a.pane) { Badge::InReview } else { badge_of(a.status) }
}

/// The stages of pipeline `g` in review: as many as its run says ([`text::in_review`]), the
/// ones finished the shortest while ([`Agent::finished`], which being looked at leaves be). A stage finishes its turn as it reports its work, and
/// the run takes the reports first come, first served, so the latest are the ones still
/// waiting; a plan that finished long ago, or a builder whose work was merged, isn't. One
/// that finished is Idle, or Done while no one has looked at it (and a stage with no pane
/// never is looked at).
pub(super) fn in_review(g: &Group) -> HashSet<AgentKey> {
    let n = text::in_review(&g.lead);
    if n == 0 {
        return HashSet::new();
    }
    let mut idle: Vec<&Agent> = g
        .members
        .iter()
        .filter(|m| m.depth == 1 && !m.agent.team.sub && matches!(m.agent.status, Status::Idle | Status::Done))
        .map(|m| &*m.agent)
        .collect();
    idle.sort_by(|a, b| b.finished.cmp(&a.finished).then(a.pane.cmp(&b.pane)));
    idle.into_iter().take(n).map(|a| a.pane).collect()
}

/// A pipeline's step bar: [`Group::steps`] with each stage's badge.
pub(super) fn step_bar(g: &Group, badge: &dyn Fn(&Agent) -> Badge) -> Vec<StepGroup> {
    let mut current_taken = false;
    g.steps()
        .iter()
        .map(|stages| {
            let badges: Vec<Badge> = stages.iter().map(|a| badge(a)).collect();
            let finished = badges.iter().filter(|b| matches!(b, Badge::Done | Badge::Idle | Badge::InReview)).count();
            let done = finished == badges.len();
            let current = !done && !current_taken;
            current_taken |= current;
            StepGroup { name: text::capitalized(step_of(&stages[0])), stages: badges, finished, done, current }
        })
        .collect()
}

/// A pipeline's meta: its folder, who started it, its tab.
pub(super) fn pipeline_meta(a: &Agent, origin: Option<&Origin>) -> Vec<Meta> {
    let mut meta: Vec<Meta> = text::folder(a).map(Meta::Text).into_iter().collect();
    meta.push(match origin {
        Some(Origin::Agent { name, .. }) => Meta::From(name.clone()),
        _ => Meta::Shell,
    });
    meta.extend(a.tab.map(Meta::Tab));
    meta
}

/// Anyone else's meta: its kind, its worktree or folder, its tab, or (a team's top row,
/// `top`) where it is when no pane shows it; a member's says nothing of that, as most stages
/// run with no pane on them.
pub(super) fn agent_meta(a: &Agent, top: bool) -> Vec<Meta> {
    let mut meta = vec![Meta::Text(a.kind.process().to_string())];
    match text::worktree(a) {
        Some((short, path)) => meta.push(Meta::Worktree { short, path }),
        None => meta.extend(text::folder(a).map(Meta::Text)),
    }
    match (a.tab, &a.source) {
        (Some(tab), _) => meta.push(Meta::Tab(tab)),
        (None, Source::Remote { pane: None, asleep, .. }) if top => meta.push(Meta::Text(if *asleep { "Asleep" } else { "Detached" }.into())),
        _ => {}
    }
    meta
}

/// The header's counts over the listed agents that aren't pipelines, each by its own status
/// (`review` is how many stages the runs say are in review).
pub(super) fn header_counts(agents: &[Arc<Agent>], review: usize) -> Vec<(Badge, String)> {
    // As the tracker counts (the tab badge): no pipelines, and a sub-agent is its agent's work.
    let listed = || agents.iter().filter(|a| a.kind != AgentKind::Pipeline && !a.team.sub);
    let needs = listed().filter(|a| a.status == Status::NeedsYou).count();
    let working = listed().filter(|a| a.status == Status::Working).count();
    [
        (Badge::NeedsYou, needs, if needs == 1 { "1 needs you".to_string() } else { format!("{needs} need you") }),
        (Badge::Working, working, format!("{working} working")),
        (Badge::InReview, review, format!("{review} in review")),
    ]
    .into_iter()
    .filter(|(_, n, _)| *n > 0)
    .map(|(b, _, text)| (b, text))
    .collect()
}
