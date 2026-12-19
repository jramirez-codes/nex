//! The Agents pane's words for a row: an agent's session name, the task its terminal's title
//! gives (a pipeline's says how its run stands), the folder it works in and, when that's a
//! worktree, its short name, and `capitalized` for a step's name. Plain strings, no drawing:
//! `rows` puts them together.

use crate::agents::group::numbered;
use crate::agents::model::{Agent, AgentKind};

/// `text` with its first letter a capital: `build` → `Build`.
pub(super) fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// The name a helper's session goes by, else what its agent is called ([`Agent::label`]).
pub(super) fn session_name(a: &Agent) -> String {
    a.session.as_deref().filter(|s| !s.is_empty()).map_or_else(|| a.label(), str::to_string)
}

/// What a row is on, for line 2: the task in its terminal's title, trimmed; `None` when
/// there is none. A pipeline's is the last thing that happened in its run, else how it
/// stands (`2 building · 1 merged`).
pub(super) fn task(a: &Agent) -> Option<String> {
    let task = a.task.as_deref()?;
    let text = if a.kind == AgentKind::Pipeline {
        let (counts, event) = nex_host::proto::split_pipeline_title(task);
        if event.is_empty() { counts } else { event }
    } else {
        task.trim()
    };
    (!text.is_empty()).then(|| text.to_string())
}

/// How a pipeline's run stands (`2 building · 1 in review`), empty when its runner doesn't
/// say (one from an older `nex-host`).
pub(super) fn counts(pipeline: &Agent) -> &str {
    pipeline.task.as_deref().map_or("", |t| nex_host::proto::split_pipeline_title(t).0)
}

/// How many of a pipeline's stages its run says are in review: the `N` of `N in review` in
/// its [`counts`], 0 when it says none.
pub(super) fn in_review(pipeline: &Agent) -> usize {
    counts(pipeline).split('\u{00b7}').find_map(|part| part.trim().strip_suffix(" in review")?.trim().parse().ok()).unwrap_or(0)
}

/// The last part of the folder an agent works in (`nex`, or a worktree's own folder), so
/// which checkout each one is in reads at a glance.
pub(super) fn folder(a: &Agent) -> Option<String> {
    let dir = a.cwd.as_ref()?;
    let name = dir.file_name().map_or_else(|| dir.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
    (!name.is_empty()).then_some(name)
}

/// The short name of the worktree an agent works in, with its path, when its folder is one
/// (its parent directory is named `worktrees`): the folder's name without the number
/// `nex-host` ends it with, and then, when what's left ends with the agent's session name
/// (without its number) or its role, just that.
/// `todo-demo-stats-1797688102` for session `stats` is `stats`.
pub(super) fn worktree(a: &Agent) -> Option<(String, String)> {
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
