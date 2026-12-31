//! The daemon's post office: who an address means, every agent's mailbox, and `recv`
//! waiting on one.
//!
//! Everything agents say to each other is a [`Message`]. Starting an agent with a task,
//! reporting back (`done`), asking and answering are all messages; what differs is their
//! [`MessageKind`]. Each one goes in its recipient's mailbox (kept in memory, and appended to
//! `~/.nex/run/mail/<id>.jsonl` as a record) and is typed into the recipient's terminal
//! (`daemon/` does that, `proto::render` writes it out), unless a `recv` is waiting for it: then
//! the `recv` gets it instead, so an agent never sees one message twice. A `recv` may take a
//! batch: every waiting message that matches, up to a limit, in one go.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use nex_host::paths;
use nex_host::proto::{Message, MessageKind, Sent, USER};

use crate::daemon::recent_mail::RecentMail;
use crate::util::Locked;

/// What address resolution needs to know about an agent.
#[derive(Clone, Debug)]
pub struct Peer {
    pub id: String,
    pub name: String,
    /// The name its CLI gave it, which is what it is listed under.
    pub shown: Option<String>,
    pub parent: Option<String>,
    pub exited: bool,
}

/// Who `to` means, for a message from `me` (none: someone at a shell), whose current task
/// came from `task_from`:
/// - `user`: someone at a shell (taken with `recv`)
/// - `@me`, `@parent`, `@children`
/// - `@task`: whoever gave `me` its current task; its parent, or `user`, if nobody did
/// - an id, or a name (one of `me`'s children first, then anyone's): the name it was spawned
///   with, or, if no running agent has that one, the name it is listed under
pub fn resolve(peers: &[Peer], me: Option<&str>, task_from: Option<&str>, to: &str) -> Result<Vec<String>, String> {
    let to = to.trim();
    let mine = || me.and_then(|m| peers.iter().find(|p| p.id == m));
    let need_me = || mine().ok_or_else(|| format!("`{to}` only means something from an agent (NEX_AGENT_ID isn't set)"));
    match to {
        "" => Err("no recipient".into()),
        USER => Ok(vec![USER.into()]),
        "@me" => Ok(vec![need_me()?.id.clone()]),
        "@parent" => Ok(vec![need_me()?.parent.clone().unwrap_or_else(|| USER.into())]),
        "@task" => match task_from {
            Some(from) => Ok(vec![from.to_string()]),
            None => Ok(vec![need_me()?.parent.clone().unwrap_or_else(|| USER.into())]),
        },
        "@children" => {
            let me = need_me()?;
            let kids: Vec<String> = peers.iter().filter(|p| p.parent.as_deref() == Some(&me.id) && !p.exited).map(|p| p.id.clone()).collect();
            if kids.is_empty() { Err("you have no running children".into()) } else { Ok(kids) }
        }
        _ => {
            if let Some(p) = peers.iter().find(|p| p.id == to) {
                return if p.exited { Err(format!("{} ({}) has exited", p.name, p.id)) } else { Ok(vec![p.id.clone()]) };
            }
            let mut named: Vec<&Peer> = peers.iter().filter(|p| p.name == to).collect();
            if named.iter().all(|p| p.exited) {
                let shown: Vec<&Peer> = peers.iter().filter(|p| !p.exited && p.shown.as_deref() == Some(to)).collect();
                if !shown.is_empty() {
                    named = shown;
                }
            }
            let live: Vec<&Peer> = named.iter().copied().filter(|p| !p.exited).collect();
            let kids: Vec<&Peer> = live.iter().copied().filter(|p| me.is_some() && p.parent.as_deref() == me).collect();
            match (kids.as_slice(), live.as_slice()) {
                ([one], _) | ([], [one]) => Ok(vec![one.id.clone()]),
                ([], []) if !named.is_empty() => Err(format!("{to} has exited")),
                ([], []) => Err(format!("no agent called {to} (see nex-host ls)")),
                (_, many) => {
                    let ids: Vec<&str> = many.iter().map(|p| p.id.as_str()).collect();
                    Err(format!("more than one agent is called {to}: use an id ({})", ids.join(", ")))
                }
            }
        }
    }
}

/// The one agent `who` (an id or a name) means, exited or not: `me`'s child of that name
/// first, then a running one, then any. A name is the one it was spawned with; only if no
/// agent at all has that one, the name it is listed under.
pub fn lookup(peers: &[Peer], me: Option<&str>, who: &str) -> Option<String> {
    if let Some(p) = peers.iter().find(|p| p.id == who) {
        return Some(p.id.clone());
    }
    let mut named: Vec<&Peer> = peers.iter().filter(|p| p.name == who).collect();
    if named.is_empty() {
        named = peers.iter().filter(|p| p.shown.as_deref() == Some(who)).collect();
    }
    let pick = |f: &dyn Fn(&Peer) -> bool| -> Option<String> {
        match named.iter().filter(|p| f(p)).collect::<Vec<_>>().as_slice() {
            [one] => Some(one.id.clone()),
            _ => None,
        }
    };
    pick(&|p| me.is_some() && p.parent.as_deref() == me).or_else(|| pick(&|p| !p.exited)).or_else(|| pick(&|_| true))
}

/// What a `recv` is waiting for. `None` matches anything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub from: Option<String>,
    pub reply_to: Option<String>,
    pub kind: Option<MessageKind>,
}

impl Filter {
    pub fn matches(&self, m: &Message) -> bool {
        self.from.as_ref().is_none_or(|f| *f == m.from)
            && self.reply_to.as_ref().is_none_or(|r| m.payload.reply_to.as_ref() == Some(r))
            && self.kind.is_none_or(|k| k == m.kind)
    }
}

/// The task an agent is working on: its message id, who gave it, and whether it has
/// reported on it yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub id: String,
    pub from: String,
    pub reported: bool,
}

/// Taken messages kept so a reply to one can still quote it.
const TAKEN_KEEP: usize = 32;

#[derive(Default)]
struct Mail {
    next_id: u64,
    /// The messages no `recv` has had.
    boxes: HashMap<String, Vec<Message>>,
    /// The last [`TAKEN_KEEP`] each mailbox's `recv`s took.
    taken: HashMap<String, VecDeque<Message>>,
    /// The ids of messages trimmed from `taken` whose whole text was saved (`more`): the
    /// files stay, since a recipient may still open them, until the mailbox is forgotten.
    trimmed: HashMap<String, Vec<String>>,
    /// The `recv`s waiting: whose mailbox, and for what.
    waiting: Vec<(u64, String, Filter)>,
    next_wait: u64,
    tasks: HashMap<String, Task>,
    /// What was just sent, for `watch`.
    recent: RecentMail,
}

#[derive(Default)]
pub struct Broker {
    mail: Mutex<Mail>,
    arrived: Condvar,
    /// Record mailboxes on disk (off in tests).
    pub record: bool,
}

/// Whether a posted message should still be typed in.
#[derive(Debug, PartialEq, Eq)]
pub enum Posted {
    /// Nobody's waiting for it: type it into the recipient's terminal.
    Type,
    /// A `recv` takes it.
    Taken,
}

impl Broker {
    pub fn new() -> Self {
        Self { record: true, ..Self::default() }
    }

    /// A message id nobody has had.
    pub fn next_id(&self) -> String {
        let mut mail = self.mail.locked();
        mail.next_id += 1;
        format!("m{}", mail.next_id)
    }

    /// The message with this id, in anyone's mailbox.
    pub fn find(&self, id: &str) -> Option<Message> {
        let mail = self.mail.locked();
        mail.boxes.values().flatten().chain(mail.taken.values().flatten()).find(|m| m.id == id).cloned()
    }

    pub fn task(&self, agent: &str) -> Option<Task> {
        self.mail.locked().tasks.get(agent).cloned()
    }

    /// Put `m` in its recipient's mailbox. A task becomes the recipient's current one; a
    /// `done` marks the sender's as reported.
    pub fn post(&self, m: Message) -> Posted {
        let mut mail = self.mail.locked();
        match m.kind {
            MessageKind::Task => {
                mail.tasks.insert(m.to.clone(), Task { id: m.id.clone(), from: m.from.clone(), reported: false });
            }
            MessageKind::Done => {
                if let Some(t) = mail.tasks.get_mut(&m.from) {
                    t.reported = true;
                }
            }
            _ => {}
        }
        if self.record {
            record(&m);
        }
        let waited = mail.waiting.iter().any(|(_, me, f)| *me == m.to && f.matches(&m));
        mail.recent.add(Sent::from(&m), Instant::now());
        mail.boxes.entry(m.to.clone()).or_default().push(m);
        drop(mail);
        self.arrived.notify_all();
        if waited { Posted::Taken } else { Posted::Type }
    }

    /// The first message for `me` matching `filter` that no `recv` has had, waiting up to
    /// `timeout` for one.
    #[cfg(test)]
    pub fn take(&self, me: &str, filter: &Filter, timeout: Duration) -> Option<Message> {
        self.take_all(me, filter, timeout, 1).pop()
    }

    /// Every message for `me` matching `filter` that no `recv` has had, oldest first, at most
    /// `max` (at least one is asked for) and at most [`TAKEN_KEEP`], so a batch never trims
    /// its own messages from those kept for replies: waiting up to `timeout` for the first,
    /// not for the rest.
    pub fn take_all(&self, me: &str, filter: &Filter, timeout: Duration, max: usize) -> Vec<Message> {
        let deadline = Instant::now() + timeout;
        let mut mail = self.mail.locked();
        mail.next_wait += 1;
        let ticket = mail.next_wait;
        mail.waiting.push((ticket, me.to_string(), filter.clone()));
        let found = loop {
            let mut batch = Vec::new();
            if let Some(b) = mail.boxes.get_mut(me)
                && b.iter().any(|m| filter.matches(m))
            {
                let mut room = max.clamp(1, TAKEN_KEEP);
                for m in std::mem::take(b) {
                    if room > 0 && filter.matches(&m) {
                        room -= 1;
                        batch.push(m);
                    } else {
                        b.push(m);
                    }
                }
            }
            if !batch.is_empty() {
                for m in &batch {
                    keep_taken(&mut mail, me, m);
                }
                break batch;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break batch;
            }
            mail = self.arrived.wait_timeout(mail, left).unwrap_or_else(std::sync::PoisonError::into_inner).0;
        };
        mail.waiting.retain(|(t, ..)| *t != ticket);
        found
    }

    /// Put `batch`, taken by a `recv` whose answer never reached its client, back at the
    /// front of each recipient's mailbox, in order, as if it had never been taken.
    pub fn put_back(&self, batch: Vec<Message>) {
        if batch.is_empty() {
            return;
        }
        let mut mail = self.mail.locked();
        for m in batch.into_iter().rev() {
            if let Some(kept) = mail.taken.get_mut(&m.to) {
                kept.retain(|t| t.id != m.id);
            }
            mail.boxes.entry(m.to.clone()).or_default().insert(0, m);
        }
        drop(mail);
        self.arrived.notify_all();
    }

    /// Whether a `recv` is waiting for a message.
    pub fn waiting(&self) -> bool {
        !self.mail.locked().waiting.is_empty()
    }

    /// The messages sent in the last few seconds, oldest first.
    pub fn recent_mail(&self) -> Vec<Sent> {
        self.mail.locked().recent.list(Instant::now())
    }

    /// Forget an agent that's gone for good: its mailbox, its task, its record on disk.
    pub fn forget(&self, agent: &str) {
        let mut mail = self.mail.locked();
        let unread = mail.boxes.remove(agent).unwrap_or_default();
        let taken = mail.taken.remove(agent).unwrap_or_default();
        let trimmed = mail.trimmed.remove(agent).unwrap_or_default();
        mail.tasks.remove(agent);
        // Under the lock, so a message posted meanwhile can't land in a record deleted after it.
        if self.record
            && let Some(d) = paths::mail_dir()
        {
            let _ = std::fs::remove_file(d.join(format!("{agent}.jsonl")));
        }
        drop(mail);
        if self.record {
            for id in unread.into_iter().chain(taken).map(|m| m.id).chain(trimmed) {
                remove_more(&id);
            }
        }
    }
}

/// Remember `m`, just taken by `me`'s `recv`, so a reply to it can still quote it; the oldest
/// beyond [`TAKEN_KEEP`] is dropped (and noted, if its whole text was saved).
fn keep_taken(mail: &mut Mail, me: &str, m: &Message) {
    let kept = mail.taken.entry(me.to_string()).or_default();
    kept.push_back(m.clone());
    if kept.len() > TAKEN_KEEP
        && let Some(old) = kept.pop_front()
        && old.more.is_some()
    {
        mail.trimmed.entry(me.to_string()).or_default().push(old.id);
    }
}

/// Delete the whole text of message `id`, saved when it was cut short (if it was).
fn remove_more(id: &str) {
    if let Some(more) = paths::mail_dir().map(|d| d.join(format!("{id}.md"))) {
        let _ = std::fs::remove_file(more);
    }
}

/// Append `m` to its recipient's record.
fn record(m: &Message) {
    let Some(dir) = paths::mail_dir() else { return };
    if std::fs::create_dir_all(&dir).is_err() || m.to.contains('/') {
        return;
    }
    let Ok(line) = serde_json::to_string(m) else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{}.jsonl", m.to))) {
        let _ = writeln!(f, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use nex_host::proto::Verdict;
    use nex_host::testing::msg;

    use super::*;

    fn peer(id: &str, name: &str, parent: Option<&str>) -> Peer {
        Peer { id: id.into(), name: name.into(), shown: None, parent: parent.map(Into::into), exited: false }
    }

    fn peers() -> Vec<Peer> {
        vec![
            peer("lead1", "lead", None),
            peer("rev1", "reviewer", Some("lead1")),
            peer("bld1", "build", Some("lead1")),
            peer("lead2", "lead2", None),
            peer("rev2", "reviewer", Some("lead2")),
            Peer { exited: true, ..peer("old1", "old", Some("lead1")) },
        ]
    }

    #[test]
    fn addresses() {
        let p = peers();
        let r = |me: Option<&str>, to: &str| resolve(&p, me, None, to);
        assert_eq!(r(Some("rev1"), "@parent"), Ok(vec!["lead1".into()]));
        assert_eq!(r(Some("lead1"), "@parent"), Ok(vec![USER.into()]), "started at a shell");
        assert_eq!(r(Some("lead1"), "@children"), Ok(vec!["rev1".into(), "bld1".into()]), "not the exited one");
        assert_eq!(r(Some("lead1"), "reviewer"), Ok(vec!["rev1".into()]), "my own child first");
        assert_eq!(r(Some("lead2"), "reviewer"), Ok(vec!["rev2".into()]));
        assert!(r(Some("bld1"), "reviewer").unwrap_err().contains("rev1, rev2"), "ambiguous elsewhere");
        assert_eq!(r(None, "bld1"), Ok(vec!["bld1".into()]));
        assert!(r(None, "old").unwrap_err().contains("exited"));
        assert!(r(None, "old1").unwrap_err().contains("exited"));
        assert!(r(None, "nobody").unwrap_err().contains("nex-host ls"));
        assert!(r(None, "@parent").is_err(), "needs an agent");
        assert_eq!(r(None, "user"), Ok(vec![USER.into()]));
        assert_eq!(resolve(&p, Some("rev1"), Some("bld1"), "@task"), Ok(vec!["bld1".into()]));
        assert_eq!(resolve(&p, Some("rev1"), None, "@task"), Ok(vec!["lead1".into()]), "falls back to the parent");
    }

    #[test]
    fn lookup_finds_exited_agents_too() {
        let p = peers();
        assert_eq!(lookup(&p, None, "old"), Some("old1".into()));
        assert_eq!(lookup(&p, Some("lead2"), "reviewer"), Some("rev2".into()));
        assert_eq!(lookup(&p, None, "reviewer"), None, "two of them");
        assert_eq!(lookup(&p, None, "bld1"), Some("bld1".into()));
        assert_eq!(lookup(&p, None, "nobody"), None);
    }

    fn shown(id: &str, name: &str, shown: &str, parent: Option<&str>) -> Peer {
        Peer { shown: Some(shown.into()), ..peer(id, name, parent) }
    }

    #[test]
    fn a_listed_name_finds_an_agent_that_no_spawn_name_does() {
        let both = |p: &[Peer], me: Option<&str>, who: &str| (resolve(p, me, None, who).ok(), lookup(p, me, who));
        let found = |id: &str| (Some(vec![id.to_string()]), Some(id.to_string()));
        assert_eq!(both(&[shown("a1", "one", "Project", None)], None, "Project"), found("a1"));
        let mut p = [shown("a1", "one", "two", None), peer("a2", "two", None)];
        assert_eq!(both(&p, None, "two"), found("a2"), "a spawn name beats a listed one");
        p[1].exited = true;
        assert_eq!(both(&p, None, "two"), (Some(vec!["a1".into()]), Some("a2".into())), "send wants a running one");
        let p = [shown("a1", "one", "Project", Some("lead1")), shown("a2", "two", "Project", Some("lead2"))];
        assert!(resolve(&p, None, None, "Project").unwrap_err().contains("a1, a2"));
        assert_eq!(lookup(&p, None, "Project"), None);
        assert_eq!(both(&p, Some("lead2"), "Project"), found("a2"), "my own child first");
    }

    fn broker() -> Broker {
        Broker { record: false, ..Broker::default() }
    }

    #[test]
    fn tasks_are_tracked_until_reported() {
        let b = broker();
        assert_eq!(b.post(msg("m1", "lead", "rev", MessageKind::Task)), Posted::Type);
        assert_eq!(b.task("rev"), Some(Task { id: "m1".into(), from: "lead".into(), reported: false }));
        b.post(msg("m2", "rev", "lead", MessageKind::Done));
        assert!(b.task("rev").unwrap().reported);
        b.post(msg("m3", "lead", "rev", MessageKind::Task));
        assert!(!b.task("rev").unwrap().reported, "a new task starts over");
        assert_eq!(b.find("m2").map(|m| m.kind), Some(MessageKind::Done));
    }

    #[test]
    fn recv_takes_each_matching_message_once() {
        let b = broker();
        b.post(msg("m1", "a", "me", MessageKind::Note));
        b.post(msg("m2", "b", "me", MessageKind::Done));
        let from_b = Filter { from: Some("b".into()), ..Filter::default() };
        assert_eq!(b.take("me", &from_b, Duration::ZERO).map(|m| m.id), Some("m2".into()));
        assert_eq!(b.take("me", &from_b, Duration::ZERO), None, "already taken");
        assert_eq!(b.take("me", &Filter::default(), Duration::ZERO).map(|m| m.id), Some("m1".into()));
        assert_eq!(b.take("other", &Filter::default(), Duration::ZERO), None);
    }

    #[test]
    fn taken_messages_are_trimmed_but_still_found() {
        let b = broker();
        for i in 1..=40 {
            b.post(msg(&format!("m{i}"), "x", "me", MessageKind::Note));
        }
        for i in 1..=40 {
            assert_eq!(b.take("me", &Filter::default(), Duration::ZERO).map(|m| m.id), Some(format!("m{i}")));
        }
        {
            let mail = b.mail.locked();
            assert!(mail.boxes.get("me").is_none_or(Vec::is_empty));
            assert_eq!(mail.taken["me"].len(), TAKEN_KEEP);
        }
        assert!(b.find("m40").is_some());
        assert_eq!(b.find("m1"), None);
        assert_eq!(b.take("me", &Filter::default(), Duration::ZERO), None);
    }

    #[test]
    fn trimmed_messages_with_saved_text_are_remembered_for_forget() {
        let b = broker();
        for i in 1..=TAKEN_KEEP + 2 {
            let mut m = msg(&format!("m{i}"), "x", "me", MessageKind::Note);
            m.more = (i == 1).then(|| "~/.nex/run/mail/m1.md".into());
            b.post(m);
            assert!(b.take("me", &Filter::default(), Duration::ZERO).is_some());
        }
        assert_eq!(b.mail.locked().trimmed["me"], ["m1"], "only the one with a file");
        b.forget("me");
        assert!(!b.mail.locked().trimmed.contains_key("me"));
    }

    #[test]
    fn forget_drops_taken_ones_too() {
        let b = broker();
        b.post(msg("m1", "x", "me", MessageKind::Note));
        assert!(b.take("me", &Filter::default(), Duration::ZERO).is_some());
        b.forget("me");
        assert_eq!(b.find("m1"), None);
    }

    #[test]
    fn a_waiting_recv_gets_the_message_instead_of_the_terminal() {
        let b = Arc::new(broker());
        let waiter = b.clone();
        let t = std::thread::spawn(move || waiter.take("me", &Filter { kind: Some(MessageKind::Done), ..Filter::default() }, Duration::from_secs(5)));
        while b.mail.locked().waiting.is_empty() {
            std::thread::yield_now();
        }
        assert_eq!(b.post(msg("m1", "x", "me", MessageKind::Note)), Posted::Type, "not what it waits for");
        assert_eq!(b.post(msg("m2", "x", "me", MessageKind::Done)), Posted::Taken);
        assert_eq!(t.join().unwrap().map(|m| m.id), Some("m2".into()));
        assert!(b.mail.locked().waiting.is_empty());
    }

    fn notes(b: &Broker, n: usize) {
        for i in 1..=n {
            b.post(msg(&format!("m{i}"), "x", "me", MessageKind::Note));
        }
    }

    fn ids(v: Vec<Message>) -> Vec<String> {
        v.into_iter().map(|m| m.id).collect()
    }

    #[test]
    fn take_all_returns_every_match_oldest_first_and_leaves_the_rest() {
        let b = broker();
        b.post(msg("m1", "a", "me", MessageKind::Note));
        b.post(msg("m2", "b", "me", MessageKind::Done));
        b.post(msg("m3", "a", "me", MessageKind::Note));
        let from_a = Filter { from: Some("a".into()), ..Filter::default() };
        assert_eq!(ids(b.take_all("me", &from_a, Duration::ZERO, 64)), ["m1", "m3"]);
        assert!(b.take_all("me", &from_a, Duration::ZERO, 64).is_empty());
        assert_eq!(ids(b.take_all("me", &Filter::default(), Duration::ZERO, 64)), ["m2"]);
    }

    #[test]
    fn take_all_respects_max_and_asks_for_at_least_one() {
        let b = broker();
        notes(&b, 3);
        assert_eq!(ids(b.take_all("me", &Filter::default(), Duration::ZERO, 2)), ["m1", "m2"]);
        assert_eq!(ids(b.take_all("me", &Filter::default(), Duration::ZERO, 2)), ["m3"]);
        notes(&b, 2);
        assert_eq!(ids(b.take_all("me", &Filter::default(), Duration::ZERO, 0)), ["m1"]);
    }

    #[test]
    fn batches_are_trimmed_like_single_takes() {
        let b = broker();
        notes(&b, 40);
        let mut got = 0;
        while got < 40 {
            got += b.take_all("me", &Filter::default(), Duration::ZERO, 7).len();
        }
        assert_eq!(b.mail.locked().taken["me"].len(), TAKEN_KEEP);
        assert!(b.find("m40").is_some());
        assert_eq!(b.find("m1"), None);
    }

    #[test]
    fn a_full_batch_keeps_its_oldest_message_for_a_reply() {
        let b = broker();
        notes(&b, 100);
        let batch = b.take_all("me", &Filter::default(), Duration::ZERO, nex_host::proto::RECV_BATCH_MAX as usize);
        assert_eq!(batch.len(), TAKEN_KEEP, "capped at what's kept for replies");
        assert!(b.find(&batch[0].id).is_some(), "a reply to the oldest of the batch still quotes it");
        assert_eq!(ids(b.take_all("me", &Filter::default(), Duration::ZERO, 64)).first().map(String::as_str), Some("m33"), "the rest wait");
    }

    #[test]
    fn a_batch_put_back_comes_first_and_in_order() {
        let b = broker();
        notes(&b, 3);
        let batch = b.take_all("me", &Filter::default(), Duration::ZERO, 2);
        b.post(msg("m4", "x", "me", MessageKind::Note));
        b.put_back(batch);
        assert!(b.mail.locked().taken["me"].is_empty(), "no longer counted as taken");
        assert_eq!(ids(b.take_all("me", &Filter::default(), Duration::ZERO, 64)), ["m1", "m2", "m3", "m4"]);
    }

    #[test]
    fn a_waiting_take_all_gets_a_message_posted_later() {
        let b = Arc::new(broker());
        let waiter = b.clone();
        let t = std::thread::spawn(move || waiter.take_all("me", &Filter::default(), Duration::from_secs(5), 64));
        while b.mail.locked().waiting.is_empty() {
            std::thread::yield_now();
        }
        b.post(msg("m1", "x", "me", MessageKind::Note));
        assert_eq!(ids(t.join().unwrap()), ["m1"]);
        assert!(b.mail.locked().waiting.is_empty());
    }

    #[test]
    fn what_is_posted_is_listed_as_recent_even_once_taken() {
        let b = Arc::new(broker());
        let waiter = b.clone();
        let t = std::thread::spawn(move || waiter.take("me", &Filter::default(), Duration::from_secs(5)));
        while b.mail.locked().waiting.is_empty() {
            std::thread::yield_now();
        }
        let mut done = msg("m1", "x", "me", MessageKind::Done);
        done.payload.verdict = Some(Verdict::Changes);
        b.post(done);
        t.join().unwrap();
        b.post(msg("m2", "x", "me", MessageKind::Note));
        let batch = b.take_all("me", &Filter::default(), Duration::ZERO, 64);
        b.put_back(batch);
        let recent: Vec<_> = b.recent_mail().into_iter().map(|s| (s.id, s.kind, s.verdict)).collect();
        assert_eq!(recent, [("m1".into(), MessageKind::Done, Some(Verdict::Changes)), ("m2".into(), MessageKind::Note, None)]);
    }
}
