//! An `each` stage: the loop that feeds `each.rs`'s queue the run's messages and does what
//! it says.

use std::collections::HashMap;
use std::io;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use nex_host::proto::{MessageKind, Payload, Verdict};

use crate::client;
use crate::pipeline::Outcome;
use crate::pipeline::each;
use crate::pipeline::spec::{Stage, fill, fill_each};

use super::inbox::Inbox;
use super::stage::Ctx;
use super::title::Title;
use super::{alive, message_body, name_of, outcome};

/// How long the `each` loop waits for a message before it looks at Enter and at what's
/// overdue again (Enter is local; what's overdue asks the daemon only about agents that
/// are past their time).
const TICK: Duration = Duration::from_secs(1);

/// The `each` stage: put every report from the run's agents in line as it comes, and give
/// them to one agent of `each`'s, one at a time (see `each.rs`). Tasks sent to the run
/// itself (another `pipe` joining it) start the stages before `each` again, on that task,
/// with their reports joining the same line. Runs until Enter; returns the exit code.
pub(super) fn run_each(
    ctx: &mut Ctx,
    each: &Stage,
    task: &str,
    results: &HashMap<String, Outcome>,
    running: Vec<(String, String)>,
    enter: &Receiver<()>,
    mut title: Title,
) -> io::Result<i32> {
    let p = ctx.p;
    let me = ctx.me.clone();
    let mut q = each::Queue::new(&each.name, p.stage_timeout());
    let now = Instant::now();
    // The run's own task came from whoever started it (nobody gives a pipeline its task,
    // so that's its parent, or the user).
    let first = q.batch("@parent", task);
    for (name, id) in &running {
        q.add(id, name, first, now);
    }
    let alive_fn: &dyn Fn(&str) -> bool = &alive;
    let mut said_idle = false;
    let inbox = Inbox::start(me.clone());
    loop {
        title.set(q.title());
        if enter.try_recv().is_ok() {
            break;
        }
        let mut actions = q.overdue(alive_fn, Instant::now());
        match inbox.next(TICK)? {
            Some(m) if m.kind == MessageKind::Task && p.joinable() => {
                let body = message_body(&m.more, m.payload.body);
                let joined = body.trim().to_string();
                println!("\n▸ {} joins with: {}", m.from_name, crate::util::first_line(&joined));
                let b = q.batch(&m.from, &joined);
                for &i in &p.groups()[0] {
                    let s = &p.stages[i];
                    // One join that can't start doesn't end the run: the others are still
                    // in line, and their reports still need the reviewer.
                    let id = match ctx.spawn(s, fill(&s.task, &joined, results), true) {
                        Ok(id) => id,
                        Err(e) => {
                            println!("✗ {} couldn't start: {e}", s.name);
                            let payload = Payload {
                                verdict: Some(Verdict::Failed),
                                ..Payload::text(format!("The pipeline couldn't start {} on your task: {e}", s.name))
                            };
                            let _ = client::send(me.clone(), m.from.clone(), MessageKind::Done, payload);
                            continue;
                        }
                    };
                    // Its own name (`build-2`), so the line tells the features apart.
                    let name = name_of(&id).unwrap_or_else(|| s.name.clone());
                    println!("▸ {name} ({}) is on it: {id}", ctx.kind(s).as_deref().unwrap_or("claude"));
                    q.add(&id, &name, b, Instant::now());
                }
            }
            Some(m) if m.kind == MessageKind::Done => {
                let from = m.from.clone();
                actions.extend(q.done(&from, outcome(m), alive_fn, Instant::now()));
            }
            _ => {}
        }
        for a in actions {
            match a {
                each::Action::Say(line) => println!("{line}"),
                each::Action::Tell { to, body, verdict } => {
                    if me.is_some() {
                        let payload = Payload { verdict: Some(verdict), ..Payload::text(body) };
                        let _ = client::send(me.clone(), to, MessageKind::Done, payload);
                    }
                }
                each::Action::SendBack { to, body } => ctx.task(&to, body)?,
                each::Action::Review { from, task, report, merged } => {
                    let body = fill_each(&fill(&each.task, &task, results), &from, &report, &merged);
                    let id = ctx.assign(each, q.reviewer.as_deref(), body)?;
                    println!("  {} ({}) is on it: {id}", each.name, ctx.kind(each).as_deref().unwrap_or("claude"));
                    q.reviewer = Some(id);
                }
            }
        }
        if q.idle() && !said_idle {
            let more =
                if p.joinable() { " Waiting for more (nex-host pipe with this pipeline, from this repository, adds to this run)." } else { "" };
            println!("\nThe line is empty.{more} Press Enter to end the run and its agents.");
        }
        said_idle = q.idle();
    }
    Ok(if q.failed() { 1 } else { 0 })
}
