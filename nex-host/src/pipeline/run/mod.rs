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
use std::time::{Duration, Instant};

use nex_host::proto::{MessageKind, Payload, Verdict};

use crate::client;
use crate::pipeline::Outcome;
use crate::pipeline::spec::{Next, Pipeline, after, fill};

mod inbox;
mod queue;
mod stage;
mod title;

use queue::run_each;
use stage::Ctx;
#[cfg(test)]
pub(super) use stage::stage_env;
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
    let me = std::env::var("NEX_AGENT_ID").ok().filter(|s| !s.is_empty());
    let mut cwd = std::env::current_dir()?;
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "pipeline".into());
    if p.worktree {
        cwd = crate::commands::worktree(&cwd, &stem)?;
        println!("worktree: {}", nex_host::paths::tilde(&cwd));
    }
    let mut ctx = Ctx { p: &p, me: me.clone(), cwd, stem, env: std::env::vars().collect(), trees: HashMap::new() };
    let timeout = p.stage_timeout();
    let groups = p.groups();
    let mut agents: HashMap<String, String> = HashMap::new();
    let mut results: HashMap<String, Outcome> = HashMap::new();
    let mut loops: HashMap<String, u32> = HashMap::new();
    let mut step = Next::Run(0, None);
    let mut title = Title::default();
    let mut at = 0;
    loop {
        let (g, sent_back_by) = match step {
            Next::Run(g, by) => (g, by),
            Next::Finished => break,
            Next::Failed(why) => {
                println!("\n✗ stopped: {why}");
                title.stage(&p, at, &format!("✗ stopped: {why}"));
                report(me.as_deref(), &format!("The pipeline stopped: {why}"), Some(Verdict::Failed));
                return Ok(Ran { code: 1, ended: false });
            }
        };
        at = g;
        // Start (or re-task) every stage of the group, then take each one's report.
        let mut running = Vec::new();
        for &i in &groups[g] {
            let s = &p.stages[i];
            let mut body = fill(&s.task, task, &results);
            if let Some(by) = &sent_back_by
                && let Some(o) = results.get(by)
            {
                body.push_str(&format!(
                    "\n\nThis is another go: {by} sent it back ({}). What it said:\n{}",
                    o.verdict.map_or("no verdict", Verdict::label),
                    o.body.trim()
                ));
            }
            let id = ctx.assign(s, agents.get(&s.name).map(String::as_str), body)?;
            let line = format!("▸ {} ({}) is on it: {id}", s.name, ctx.kind(s).as_deref().unwrap_or("claude"));
            println!("{line}");
            title.stage(&p, g, &line);
            agents.insert(s.name.clone(), id.clone());
            running.push((s.name.clone(), id));
        }
        if let Some(each) = groups.get(g + 1).map(|n| &p.stages[n[0]]).filter(|s| s.each) {
            let code = run_each(&mut ctx, each, task, &results, running, enter, title)?;
            return Ok(Ran { code, ended: true });
        }
        for (name, id) in running {
            let o = wait_done(me.as_deref(), &id, timeout)?;
            let mark = match o.verdict {
                Some(Verdict::Failed) => "✗",
                Some(Verdict::Changes) => "↺",
                _ => "✓",
            };
            let verdict = o.verdict.map(|v| format!(" [{}]", v.label())).unwrap_or_default();
            let pr = o.pr.as_ref().map(|p| format!(" (PR {p})")).unwrap_or_default();
            let line = format!("{mark} {name}{verdict}{pr}: {}", crate::util::first_line(&o.body));
            println!("{line}");
            title.stage(&p, g, &line);
            results.insert(name, o);
        }
        step = after(&p, g, &results, &mut loops);
        if let Next::Run(back, Some(by)) = &step {
            let to = &p.stages[groups[*back][0]].name;
            let line = format!(
                "↺ {by} sent it back to {to} ({}/{})",
                loops[by],
                p.stages.iter().find(|s| s.name == *by).and_then(|s| s.retry.as_ref()).map_or(0, |r| r.max)
            );
            println!("{line}");
            title.stage(&p, g, &line);
        }
    }
    let last = &p.stages[groups[groups.len() - 1][0]].name;
    let summary = results.get(last).map(|o| o.body.trim().to_string()).unwrap_or_default();
    println!("\n✓ finished. {last} said:\n{summary}");
    title.stage(&p, at, &format!("✓ finished. {last} said: {}", crate::util::first_line(&summary)));
    report(me.as_deref(), &format!("The pipeline finished. {last} said:\n{summary}"), Some(Verdict::Approved));
    Ok(Ran { code: 0, ended: false })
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

/// The next `done` from `id`, waiting up to `timeout` (in turns, as one `recv` waits an
/// hour at most).
fn wait_done(me: Option<&str>, id: &str, timeout: Duration) -> io::Result<Outcome> {
    let deadline = Instant::now() + timeout;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(Outcome { verdict: Some(Verdict::Failed), ..Outcome::text(format!("{id} didn't report in time")) });
        }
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
    fn a_verdict_this_version_doesnt_know_is_a_failure() {
        let o = outcome(message("done", r#","verdict":"maybe""#));
        assert_eq!(o.verdict, Some(Verdict::Failed));
        assert_eq!(o.body, "x");
        assert_eq!(outcome(message("done", r#","verdict":"changes""#)).verdict, Some(Verdict::Changes));
        assert_eq!(outcome(message("done", "")).verdict, None);
    }
}
