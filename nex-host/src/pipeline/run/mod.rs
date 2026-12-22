//! Running a pipeline: starting each group of stages, taking their reports, and for an
//! `each` stage, feeding its queue (`each.rs`) until Enter ends the run; its messages
//! arrive through one waiting `recv`, in batches.
//!
//! The run keeps its terminal's title saying how it stands and what happened last
//! ([`Title`]): the daemon reports a session's title, and nex's Agents pane shows it on the
//! pipeline's card.

use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nex_host::proto::{Message, MessageKind, Payload, Request, Verdict};

use crate::client;
use crate::pipeline::Outcome;
use crate::pipeline::each;
use crate::pipeline::spec::{Next, Pipeline, Stage, after, fill, fill_each};
use crate::util::Locked;

/// How long the `each` loop waits for a message before it looks at Enter and at what's
/// overdue again (Enter is local; what's overdue asks the daemon only about agents that
/// are past their time).
const TICK: Duration = Duration::from_secs(1);

/// How a run went: its exit code, and whether Enter already ended it (an `each` run
/// listens for more until then).
pub struct Ran {
    pub code: i32,
    pub ended: bool,
}

/// The run's terminal title (OSC 0), set again only when it changes, and only on a
/// terminal: output that's piped or kept in a file stays free of escape sequences.
#[derive(Default)]
struct Title(String);

impl Title {
    fn set(&mut self, title: String) {
        if title != self.0 {
            if let Some(osc) = osc_title(&title, io::stdout().is_terminal()) {
                print!("{osc}");
                let _ = io::stdout().flush();
            }
            self.0 = title;
        }
    }

    /// A run without an `each` stage: which group of stages it's on, and the line it just
    /// printed.
    fn stage(&mut self, p: &Pipeline, g: usize, event: &str) {
        self.set(nex_host::proto::pipeline_title(&stage_counts(p, g), event));
    }
}

/// What sets a terminal's title to `title`; nothing when there's no terminal to take it.
fn osc_title(title: &str, terminal: bool) -> Option<String> {
    terminal.then(|| format!("\x1b]0;{title}\x07"))
}

/// Where a run without a queue stands: `stage 2 of 3: review` (stages run together joined
/// with `+`).
fn stage_counts(p: &Pipeline, g: usize) -> String {
    let groups = p.groups();
    let names: Vec<&str> = groups.get(g).into_iter().flatten().map(|&i| p.stages[i].name.as_str()).collect();
    format!("stage {} of {}: {}", g + 1, groups.len(), names.join(" + "))
}

/// What a run keeps across its stages.
struct Ctx<'a> {
    p: &'a Pipeline,
    me: Option<String>,
    cwd: PathBuf,
    stem: String,
    env: Vec<(String, String)>,
    /// Stage name → the worktree it was given (kept across retries).
    trees: HashMap<String, PathBuf>,
}

impl Ctx<'_> {
    /// Start stage `s` on `body` in a fresh agent: in its worktree (a new one when `fresh`,
    /// else the one it had) or the run's folder, as one of the run's children.
    fn spawn(&mut self, s: &Stage, body: String, fresh: bool) -> io::Result<String> {
        let dir = if !s.worktree {
            self.cwd.clone()
        } else if let Some(t) = self.trees.get(&s.name).filter(|_| !fresh) {
            t.clone()
        } else {
            let t = crate::commands::worktree(&self.cwd, &format!("{}-{}", self.stem, s.name))?;
            println!("worktree ({}): {}", s.name, nex_host::paths::tilde(&t));
            self.trees.entry(s.name.clone()).or_insert_with(|| t.clone());
            t
        };
        let r = client::request(
            &Request::Spawn {
                name: s.name.clone(),
                kind: self.kind(s),
                argv: s.command.clone().unwrap_or_default(),
                cwd: Some(dir.to_string_lossy().into_owned()),
                env: Some(stage_env(&self.env, s)),
                parent: self.me.clone(),
                role: Some(s.role.clone().unwrap_or_else(|| s.name.clone())),
                task: body,
            },
            true,
        )?;
        Ok(r.id.unwrap_or_default())
    }

    /// Give agent `id` a new task.
    fn task(&self, id: &str, body: String) -> io::Result<()> {
        client::send(self.me.clone(), id, MessageKind::Task, Payload::text(body))?;
        Ok(())
    }

    /// Give stage `s`'s agent `body`: `id` gets it as a new task if it's still alive, else a
    /// fresh agent is started on it. Returns the id of the one that has it.
    fn assign(&mut self, s: &Stage, id: Option<&str>, body: String) -> io::Result<String> {
        match id {
            Some(id) if alive(id) => {
                self.task(id, body)?;
                Ok(id.into())
            }
            _ => self.spawn(s, body, false),
        }
    }

    fn kind(&self, s: &Stage) -> Option<String> {
        s.kind.clone().or_else(|| self.p.kind.clone())
    }
}

/// The runner's environment with stage `s`'s `env` on top.
pub(super) fn stage_env(base: &[(String, String)], s: &Stage) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = base.iter().filter(|(k, _)| !s.env.contains_key(k)).cloned().collect();
    env.extend(s.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    env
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

/// The `each` stage: put every report from the run's agents in line as it comes, and give
/// them to one agent of `each`'s, one at a time (see `each.rs`). Tasks sent to the run
/// itself (another `pipe` joining it) start the stages before `each` again, on that task,
/// with their reports joining the same line. Runs until Enter; returns the exit code.
fn run_each(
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

/// How long the inbox's one `recv` waits in the daemon before it asks again: also how long
/// its thread can outlive the run.
const INBOX_WAIT: Duration = Duration::from_secs(30);

/// The run's messages as they come, taken by a thread that waits in the daemon (`recv`), so
/// the loop doesn't ask every second. Each `recv` takes everything waiting, so a burst of
/// reports is one round trip. When the run stops listening (the inbox is dropped,
/// on Enter or an error) nothing it took is lost: what's still queued, and whatever the
/// thread's last `recv` takes after that, goes back to the run's mailbox (see [`repost`]).
struct Inbox {
    rx: Receiver<io::Result<Message>>,
    /// Set when the run stops listening; checked under the lock before each hand-over, so
    /// after it's set nothing more reaches `rx`.
    stopped: Arc<Mutex<bool>>,
    me: Option<String>,
}

impl Inbox {
    fn start(me: Option<String>) -> Inbox {
        let (tx, rx) = std::sync::mpsc::channel();
        let stopped = Arc::new(Mutex::new(false));
        let (who, stop) = (me.clone(), stopped.clone());
        std::thread::spawn(move || {
            loop {
                let r = client::recv_all(who.clone(), None, None, None, INBOX_WAIT);
                let stopped = stop.locked();
                match r {
                    Ok(batch) => hand_over(batch, *stopped, &tx, |m| repost(who.as_deref(), m)),
                    Err(e) => {
                        if !*stopped {
                            let _ = tx.send(Err(e));
                        }
                        return;
                    }
                }
                if *stopped {
                    return;
                }
            }
        });
        Inbox { rx, stopped, me }
    }

    /// The next message, if one comes within `wait`.
    fn next(&self, wait: Duration) -> io::Result<Option<Message>> {
        match self.rx.recv_timeout(wait) {
            Ok(Ok(m)) => Ok(Some(m)),
            Ok(Err(e)) => Err(e),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(io::Error::other("lost the daemon")),
        }
    }
}

/// Give a batch the inbox took to the run, in order: when the run `stopped` listening, or
/// once its receiver is gone, each message that's left goes to `repost` instead.
fn hand_over(batch: Vec<Message>, stopped: bool, tx: &Sender<io::Result<Message>>, mut repost: impl FnMut(Message)) {
    let mut gone = stopped;
    for m in batch {
        if gone {
            repost(m);
        } else if let Err(e) = tx.send(Ok(m)) {
            gone = true;
            if let Ok(m) = e.0 {
                repost(m);
            }
        }
    }
}

impl Drop for Inbox {
    fn drop(&mut self) {
        *self.stopped.locked() = true;
        for m in self.rx.try_iter().filter_map(Result::ok) {
            repost(self.me.as_deref(), m);
        }
    }
}

/// Put `m`, taken by the inbox but never handled, back in the run's mailbox, from its
/// sender, as it was (whole body, its `reply_to`). A pipeline's mail isn't typed in, so it
/// waits there for the next `recv`. One of a kind this version doesn't know is dropped
/// (see [`repostable`]); a verdict it doesn't know goes back as failed, as the run would
/// have taken it (see [`outcome`]): sent on as `unknown`, no daemon would take it.
fn repost(me: Option<&str>, m: Message) {
    if !repostable(&m) {
        return;
    }
    let body = message_body(&m.more, m.payload.body.clone());
    let to = me.unwrap_or(nex_host::proto::USER).to_string();
    let verdict = m.payload.verdict.map(known_verdict);
    let payload = Payload { body, verdict, ..m.payload };
    let _ = client::send(Some(m.from), to, m.kind, payload);
}

/// Whether `m` can be sent again: not when its kind is one this version read as `Unknown`,
/// which would go as `unknown`, a word no daemon takes (and that the run never handles).
fn repostable(m: &Message) -> bool {
    m.kind != MessageKind::Unknown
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

    #[test]
    fn a_run_without_a_queue_says_which_stage_it_is_on() {
        let stage = |name: &str, more: &str| format!("[[stage]]\nname='{name}'\ntask='x'\n{more}\n");
        let p = Pipeline::parse(&[stage("plan", ""), stage("build", ""), stage("tests", "parallel=true"), stage("review", "")].concat()).unwrap();
        assert_eq!(stage_counts(&p, 0), "stage 1 of 3: plan");
        assert_eq!(stage_counts(&p, 1), "stage 2 of 3: build + tests");
        assert_eq!(stage_counts(&p, 2), "stage 3 of 3: review");
        assert_eq!(
            nex_host::proto::pipeline_title(&stage_counts(&p, 2), "✓ build [approved] (PR 7): done"),
            "stage 3 of 3: review — ✓ build [approved] (PR 7): done"
        );
    }

    fn message(kind: &str, verdict: &str) -> Message {
        let line = format!(r#"{{"id":"m1","from":"a","from_name":"a","to":"b","to_name":"b","kind":"{kind}","body":"x"{verdict},"sent":0}}"#);
        serde_json::from_str::<Message>(&line).unwrap()
    }

    #[test]
    fn a_batch_is_handed_over_in_order() {
        let (tx, rx) = std::sync::mpsc::channel();
        let batch = vec![message("note", ""), message("done", r#","verdict":"approved""#)];
        let mut reposted = vec![];
        hand_over(batch, false, &tx, |m| reposted.push(m));
        assert!(reposted.is_empty());
        let kinds: Vec<_> = rx.try_iter().map(|m| m.unwrap().kind).collect();
        assert_eq!(kinds, [MessageKind::Note, MessageKind::Done]);
    }

    #[test]
    fn a_batch_taken_after_the_run_stopped_is_all_reposted() {
        let (tx, rx) = std::sync::mpsc::channel();
        let batch = vec![message("note", ""), message("done", r#","verdict":"approved""#)];
        let mut reposted = vec![];
        hand_over(batch, true, &tx, |m| reposted.push(m.kind));
        assert_eq!(reposted, [MessageKind::Note, MessageKind::Done]);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_batch_for_a_dropped_receiver_is_reposted() {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(rx);
        let batch = vec![message("note", ""), message("done", r#","verdict":"approved""#)];
        let mut reposted = vec![];
        hand_over(batch, false, &tx, |m| reposted.push(m.kind));
        assert_eq!(reposted, [MessageKind::Note, MessageKind::Done]);
    }

    #[test]
    fn messages_of_unknown_kinds_are_not_reposted() {
        assert!(repostable(&message("done", r#","verdict":"approved""#)));
        assert!(repostable(&message("note", "")));
        assert!(repostable(&message("done", r#","verdict":"maybe""#)), "its verdict goes back as failed");
        assert!(!repostable(&message("handoff", "")), "a kind this version doesn't know");
    }

    #[test]
    fn a_verdict_this_version_doesnt_know_is_a_failure() {
        let o = outcome(message("done", r#","verdict":"maybe""#));
        assert_eq!(o.verdict, Some(Verdict::Failed));
        assert_eq!(o.body, "x");
        assert_eq!(outcome(message("done", r#","verdict":"changes""#)).verdict, Some(Verdict::Changes));
        assert_eq!(outcome(message("done", "")).verdict, None);
    }

    #[test]
    fn the_title_is_only_set_on_a_terminal() {
        assert_eq!(osc_title("stage 1 of 3: plan", true).as_deref(), Some("\x1b]0;stage 1 of 3: plan\x07"));
        assert_eq!(osc_title("stage 1 of 3: plan", false), None);
    }
}
