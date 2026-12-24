//! The Agents pane's words for a row: an agent's session name, the task its terminal's title
//! gives (a pipeline's says how its run stands), the folder it works in and, when that's a
//! worktree, its short name, and `capitalized` for a step's name. Plain strings, no drawing:
//! `rows` puts them together.

use crate::agents::group::numbered;
use crate::agents::model::{Agent, AgentKind};

/// `text` with its first letter a capital: `build` → `Build`.
pub(in crate::agents::view) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// The name a helper's session goes by, else what its agent is called ([`Agent::label`]).
pub(in crate::agents::view) fn session_name(a: &Agent) -> String {
    a.session.as_deref().filter(|s| !s.is_empty()).map_or_else(|| a.label(), str::to_string)
}

/// What a row is on, for line 2: the task in its terminal's title, trimmed; `None` when
/// there is none. A pipeline's is the last thing that happened in its run, else how it
/// stands (`2 building · 1 merged`).
pub(in crate::agents::view) fn task(a: &Agent) -> Option<String> {
    let task = a.task.as_deref()?;
    let text = if a.kind == AgentKind::Pipeline {
        let (counts, event) = nex_host::proto::split_pipeline_title(task);
        if let Some(end) = finish(event) {
            return Some(end.words);
        }
        if event.is_empty() { counts } else { event }
    } else {
        task.trim()
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// How a pipeline's run ended, read from its last event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::agents::view) struct Finish {
    /// Everything it made was approved.
    pub(in crate::agents::view) ok: bool,
    /// Said for line 2: `Finished · build (PR 7) merged`, `Finished · build not approved`.
    pub(in crate::agents::view) words: String,
}

/// The end of a run, if `event` (the event part of a pipeline's title) says it ended:
/// `✗ finished. merge approved 0: nothing; not approved: build` reads `Finished · build not
/// approved`, failed.
pub(in crate::agents::view) fn finish(event: &str) -> Option<Finish> {
    let mark = event.trim_start().chars().next()?;
    // A run that stopped part way failed; its own words say why.
    if is_stopped(event) {
        return Some(Finish { ok: false, words: event.trim().to_string() });
    }
    let rest = event.trim_start().trim_start_matches(['\u{2713}', '\u{2717}']).trim_start();
    let summary = rest.strip_prefix("finished.")?.trim();
    let mut said = vec!["Finished".to_string()];
    let mut failed = mark == '\u{2717}';
    for part in summary.split(';').map(str::trim).filter(|p| !p.is_empty()) {
        if let Some(list) = part.strip_prefix("not approved:") {
            let list = list.trim();
            if !list.is_empty() && list != "nothing" {
                said.push(format!("{list} not approved"));
                failed = true;
            }
        } else if let Some((_, list)) = part.strip_prefix("merge approved").and_then(|p| p.split_once(':')) {
            let list = list.trim();
            if !list.is_empty() && list != "nothing" {
                said.push(format!("{list} merged"));
            }
        } else {
            said.push(part.to_string());
        }
    }
    Some(Finish { ok: !failed, words: said.join(" \u{00b7} ") })
}

/// How a pipeline's run stands (`2 building · 1 in review`), empty when its runner doesn't
/// say (one from an older `nex-host`).
pub(in crate::agents::view) fn counts(pipeline: &Agent) -> &str {
    pipeline.task.as_deref().map_or("", |t| nex_host::proto::split_pipeline_title(t).0)
}

/// How many of a pipeline's stages its run says are in review: the `N` of `N in review` in
/// its [`counts`], 0 when it says none.
pub(in crate::agents::view) fn in_review(pipeline: &Agent) -> usize {
    counts(pipeline).split('\u{00b7}').find_map(|part| part.trim().strip_suffix(" in review")?.trim().parse().ok()).unwrap_or(0)
}

/// Whether a pipeline's run goes on, as its title says; `None` with no title to go by. One that
/// stopped doesn't, whatever its last counts. A queue's counts say it otherwise, as its event
/// can't: it says `finished.` once per batch, and a late report can take that one's place. A run
/// without a queue goes on until it says `finished.`.
pub(in crate::agents::view) fn goes_on(pipeline: &Agent) -> Option<bool> {
    let (counts, event) = nex_host::proto::split_pipeline_title(pipeline.task.as_deref()?);
    if is_stopped(event) {
        return Some(false);
    }
    let queue = counts.split('\u{00b7}').filter_map(|part| {
        let (n, what) = part.trim().split_once(' ')?;
        n.parse::<usize>().ok()?;
        match what {
            "building" | "in review" | "sent back" => Some(true),
            "merged" | "failed" => Some(false),
            _ => None,
        }
    });
    Some(queue.reduce(|a, b| a || b).unwrap_or_else(|| finish(event).is_none()))
}

/// Whether `event` says a run stopped part way: `✗ stopped: <why>`.
fn is_stopped(event: &str) -> bool {
    event.trim_start().trim_start_matches(['\u{2713}', '\u{2717}']).trim_start().starts_with("stopped:")
}

/// The last part of the folder an agent works in (`nex`, or a worktree's own folder), so
/// which checkout each one is in reads at a glance.
pub(in crate::agents::view) fn folder(a: &Agent) -> Option<String> {
    let dir = a.cwd.as_ref()?;
    let name = dir.file_name().map_or_else(|| dir.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    (!name.is_empty()).then_some(name)
}

/// The short name of the worktree an agent works in, with its path, when its folder is one
/// (its parent directory is named `worktrees`): the folder's name without the number
/// `nex-host` ends it with, and then, when what's left ends with the agent's session name
/// (without its number) or its role, just that.
/// `todo-demo-stats-1797688102` for session `stats` is `stats`.
pub(in crate::agents::view) fn worktree(a: &Agent) -> Option<(String, String)> {
    let dir = a.cwd.as_deref()?;
    if dir.parent()?.file_name()? != "worktrees" {
        return None;
    }
    let name = dir.file_name()?.to_string_lossy();
    let stem = numbered(&name).0;
    let session = a.session.as_deref().map(|s| numbered(s.trim()).0);
    let role = a.team.role.as_deref().map(str::trim);
    let short = [session, role].into_iter().flatten().filter(|w| !w.is_empty()).find(|w| ends_with_word(stem, w)).unwrap_or(stem);
    Some((short.to_string(), dir.to_string_lossy().into_owned()))
}

/// Whether `name` ends with `-word`.
fn ends_with_word(name: &str, word: &str) -> bool {
    name.strip_suffix(word).is_some_and(|rest| rest.ends_with('-'))
}
