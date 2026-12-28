//! Running a pipeline: starting each group of stages, taking their reports, and for an
//! `each` stage, feeding its queue (`each.rs`) until Enter ends the run; its messages
//! arrive through one waiting `recv`, in batches. Start with [`run`], below.
//!
//! The run keeps its terminal's title saying how it stands and what happened last
//! (`title.rs`): the daemon reports a session's title, and nex's Agents pane shows it on the
//! pipeline's card.
//!
//! ```text
//! mod.rs    a run, group by group, and its end
//! queue.rs  an `each` stage's loop
//! stage.rs  giving a stage's agent its task
//! title.rs  the run's terminal title
//! inbox.rs  the run's mail, as it comes
//! ```

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::Duration;

use nex_host::awake::{self, Moment};
use nex_host::proto::{MessageKind, Payload, Verdict};

use crate::client;
use crate::pipeline::Outcome;
use crate::pipeline::due::{Due, limited_since};
use crate::pipeline::spec::{Next, Pipeline, after, fill};
use crate::util::now_ms;

mod inbox;
mod queue;
mod stage;
mod title;

use queue::run_each;
use stage::Ctx;
#[cfg(test)]
pub(super) use stage::{kind_of, stage_env};
use title::Title;

/// How a run went: its exit code, and whether Enter already ended it (an `each` run
/// listens for more until then).
pub struct Ran {
    pub code: i32,
    pub ended: bool,
}

/// Run the pipeline in `file` on `task`, here: what `pipe` starts in a session of its own.
/// `enter` gets a line each time Enter is pressed.
pub fn run(file: &Path, task: &str, enter: &Receiver<()>) -> io::Result<Ran> {
    let text = std::fs::read_to_string(file)?;
    let p = Pipeline::parse(&text).map_err(|e| io::Error::other(format!("{}: {e}", file.display())))?;
    // For stage timeouts: neither a suspend nor a usage limit counts toward one.
    awake::watch();
    let me = std::env::var("NEX_AGENT_ID").ok().filter(|s| !s.is_empty());
    let mut cwd = std::env::current_dir()?;
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "pipeline".into());
    if p.worktree {
        cwd = crate::commands::worktree(&cwd, &stem)?;
        println!("worktree: {}", nex_host::paths::tilde(&cwd));
    }
    let mut ctx =
        Ctx { p: &p, me, cwd, stem, env: std::env::vars().collect(), trees: HashMap::new(), agents: HashMap::new(), title: Title::default() };
    let ran = run_groups(&mut ctx, task, enter);
    // An error ends the run too: its title mustn't go on saying it's at work.
    if let Err(e) = &ran {
        ctx.title.stopped(&p, &e.to_string());
    }
    ran
}

/// Every group of stages in turn, to the run's end.
fn run_groups(ctx: &mut Ctx, task: &str, enter: &Receiver<()>) -> io::Result<Ran> {
    let p = ctx.p;
    let groups = p.groups();
    let mut results: HashMap<String, Outcome> = HashMap::new();
    let mut loops: HashMap<String, u32> = HashMap::new();
    let mut step = Next::Run(0, None);
    let mut at = 0;
    loop {
        let (g, sent_back_by) = match step {
            Next::Run(g, by) => (g, by),
            Next::Finished => break,
            Next::Failed(why) => return Ok(stopped(ctx, at, &why)),
        };
        at = g;
        // Start (or re-task) every stage of the group, then take each one's report.
        let running = start_group(ctx, g, task, sent_back_by.as_deref(), &results)?;
        if let Some(each) = groups.get(g + 1).map(|n| &p.stages[n[0]]).filter(|s| s.each) {
            let code = run_each(ctx, each, task, &results, running, enter)?;
            return Ok(Ran { code, ended: true });
        }
        for (name, id) in running {
            let o = take_report(ctx, g, &name, &id)?;
            results.insert(name, o);
        }
        step = after(p, g, &results, &mut loops);
        say_sent_back(ctx, g, &step, &loops);
    }
    Ok(finished(ctx, at, &results))
}

/// Start (or re-task) every stage of group `g`; returns each one's name and agent id.
fn start_group(
    ctx: &mut Ctx,
    g: usize,
    task: &str,
    sent_back_by: Option<&str>,
    results: &HashMap<String, Outcome>,
) -> io::Result<Vec<(String, String)>> {
    let p = ctx.p;
    let mut running = Vec::new();
    for &i in &p.groups()[g] {
        let s = &p.stages[i];
        let mut body = fill(&s.task, task, results);
        if let Some(by) = sent_back_by
            && let Some(o) = results.get(by)
        {
            body.push_str(&another_go(by, o));
        }
        let previous = ctx.agents.get(&s.name).cloned();
        let id = ctx.assign(s, previous.as_deref(), body)?;
        let line = format!("▸ {} ({}) is on it: {id}", s.name, ctx.kind(s).as_deref().unwrap_or("claude"));
        println!("{line}");
        ctx.title.stage(p, g, &line);
        ctx.agents.insert(s.name.clone(), id.clone());
        running.push((s.name.clone(), id));
    }
    Ok(running)
}

/// What's added to a stage's task when stage `by` sent the run back to it with `o`.
fn another_go(by: &str, o: &Outcome) -> String {
    format!("\n\nThis is another go: {by} sent it back ({}). What it said:\n{}", o.verdict.map_or("no verdict", Verdict::label), o.body.trim())
}

/// Wait for stage `name`'s agent `id` to report, and say how it went.
fn take_report(ctx: &mut Ctx, g: usize, name: &str, id: &str) -> io::Result<Outcome> {
    let o = wait_done(ctx.me.as_deref(), id, ctx.p.stage_timeout())?;
    let mark = match o.verdict {
        Some(Verdict::Failed) => "✗",
        Some(Verdict::Changes) => "↺",
        _ => "✓",
    };
    let verdict = o.verdict.map(|v| format!(" [{}]", v.label())).unwrap_or_default();
    let pr = o.pr.as_ref().map(|p| format!(" (PR {p})")).unwrap_or_default();
    let line = format!("{mark} {name}{verdict}{pr}: {}", crate::util::first_line(&o.body));
    println!("{line}");
    ctx.title.stage(ctx.p, g, &line);
    Ok(o)
}

/// Say that the run is going back, when group `g`'s reports made `step` do that.
fn say_sent_back(ctx: &mut Ctx, g: usize, step: &Next, loops: &HashMap<String, u32>) {
    let Next::Run(back, Some(by)) = step else { return };
    let p = ctx.p;
    let to = &p.stages[p.groups()[*back][0]].name;
    let line = format!(
        "↺ {by} sent it back to {to} ({}/{})",
        loops[by],
        p.stages.iter().find(|s| s.name == *by).and_then(|s| s.retry.as_ref()).map_or(0, |r| r.max)
    );
    println!("{line}");
    ctx.title.stage(p, g, &line);
}

/// The end of a run that stopped at group `at`.
fn stopped(ctx: &mut Ctx, at: usize, why: &str) -> Ran {
    println!("\n✗ stopped: {why}");
    ctx.title.stage(ctx.p, at, &format!("✗ stopped: {why}"));
    report(ctx.me.as_deref(), &format!("The pipeline stopped: {why}"), Some(Verdict::Failed));
    Ran { code: 1, ended: false }
}

/// The end of a run whose last group, `at`, is done: what the last stage said.
fn finished(ctx: &mut Ctx, at: usize, results: &HashMap<String, Outcome>) -> Ran {
    let p = ctx.p;
    let groups = p.groups();
    let last = &p.stages[groups[groups.len() - 1][0]].name;
    let summary = results.get(last).map(|o| o.body.trim().to_string()).unwrap_or_default();
    println!("\n✓ finished. {last} said:\n{summary}");
    ctx.title.stage(p, at, &format!("✓ finished. {last} said: {}", crate::util::first_line(&summary)));
    report(ctx.me.as_deref(), &format!("The pipeline finished. {last} said:\n{summary}"), Some(Verdict::Approved));
    Ran { code: 0, ended: false }
}

/// What a `done` reported: its fields, and its whole body. A verdict this version doesn't
/// know (from a newer nex-host) counts as failed: the run stops rather than take it for
/// success.
fn outcome(m: nex_host::proto::Message) -> Outcome {
    let body = message_body(&m.more, m.payload.body);
    let verdict = m.payload.verdict.map(known_verdict);
    Outcome { body, reply_to: None, verdict, ..m.payload }
}

/// `v`, or [`Verdict::Failed`] for one this version doesn't know.
fn known_verdict(v: Verdict) -> Verdict {
    if v == Verdict::Unknown { Verdict::Failed } else { v }
}

/// A message's whole body: what was cut short is in the file `more` names.
fn message_body(more: &Option<String>, body: String) -> String {
    match more {
        Some(path) => std::fs::read_to_string(nex_host::paths::expand_home(path)).unwrap_or(body),
        None => body,
    }
}

/// The name agent `id` goes by.
fn name_of(id: &str) -> Option<String> {
    client::session(id).map(|s| s.name)
}

fn alive(id: &str) -> bool {
    client::session(id).is_some_and(|s| s.exit.is_none())
}

/// How much of the time awake since `from` (unix ms) agent `id` was stopped by a usage limit.
fn limited(id: &str, from: u64) -> Duration {
    client::session(id).map_or(Duration::ZERO, |s| limited_since(&s.limited, from, now_ms(), awake::suspended))
}

/// The next `done` from `id`, waiting up to `timeout`, not counting time it's stopped by a
/// usage limit (in turns, as one `recv` waits an hour at most).
fn wait_done(me: Option<&str>, id: &str, timeout: Duration) -> io::Result<Outcome> {
    let mut due = Due::new(Moment::now(), timeout);
    loop {
        if due.late(Moment::now(), |from| limited(id, from)) {
            return Ok(Outcome { verdict: Some(Verdict::Failed), ..Outcome::text(format!("{id} didn't report in time")) });
        }
        // Never zero, so this can't spin.
        let left = due.left(Moment::now()).max(Duration::from_millis(1));
        match client::recv(me.map(Into::into), Some(id.into()), None, Some(MessageKind::Done), left) {
            Ok(Some(m)) => return Ok(outcome(m)),
            Ok(None) => {}
            Err(e) => return Err(e),
        }
    }
}

/// Tell whoever gave this pipeline its task (if an agent did) how it went.
fn report(me: Option<&str>, body: &str, verdict: Option<Verdict>) {
    if me.is_some() {
        let _ = client::send(me.map(Into::into), "@task", MessageKind::Done, Payload { verdict, ..Payload::text(body) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nex_host::proto::Message;

    pub(super) fn message(kind: &str, verdict: &str) -> Message {
        let line = format!(r#"{{"id":"m1","from":"a","from_name":"a","to":"b","to_name":"b","kind":"{kind}","body":"x"{verdict},"sent":0}}"#);
        serde_json::from_str::<Message>(&line).unwrap()
    }

    #[test]
    fn another_go_says_who_sent_it_back_with_what_verdict() {
        let changes = outcome(message("done", r#","verdict":"changes""#));
        assert_eq!(another_go("review", &changes), "\n\nThis is another go: review sent it back (changes). What it said:\nx");
        let none = outcome(message("done", ""));
        assert_eq!(another_go("review", &none), "\n\nThis is another go: review sent it back (no verdict). What it said:\nx");
    }

    #[test]
    fn a_verdict_this_version_doesnt_know_is_a_failure() {
        let o = outcome(message("done", r#","verdict":"maybe""#));
        assert_eq!(o.verdict, Some(Verdict::Failed));
        assert_eq!(o.body, "x");
        assert_eq!(outcome(message("done", r#","verdict":"changes""#)).verdict, Some(Verdict::Changes));
        assert_eq!(outcome(message("done", "")).verdict, None);
    }
}
