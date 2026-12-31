//! What the daemon holds, shared by every connection and its background threads: the
//! agents, the post office, the messages waiting to be typed in, and the counters. Its fields
//! are private: the rest of the daemon goes through the methods here, so what happens under
//! which lock is decided in this one file.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nex_host::proto;

use crate::daemon::agent::Agent;
use crate::daemon::broker::{Broker, Peer};
use crate::util::{Locked, now_ms};

pub(super) struct State {
    agents: Mutex<HashMap<String, Arc<Agent>>>,
    clients: AtomicUsize,
    next_token: AtomicU64,
    broker: Broker,
    /// Messages to type in once their recipient can take them: started up, and not asking
    /// the user something.
    pending: Mutex<Vec<(String, String)>>,
    /// A newer nex-host is installed and this one is on its way out (see `retire.rs`): set
    /// under the `agents` lock, after which nothing is started.
    retiring: AtomicBool,
    /// The session list as `watch` sends it (one JSON line, without the newline), and when it
    /// was made: every watcher shares it (see [`State::sessions_line`]).
    snapshot: Mutex<Option<(Instant, Arc<str>)>>,
}

impl State {
    /// An empty daemon, its post office recording mailboxes on disk.
    pub(super) fn new() -> Self {
        Self::with_broker(Broker::new())
    }

    fn with_broker(broker: Broker) -> Self {
        Self {
            agents: Mutex::new(HashMap::new()),
            clients: AtomicUsize::new(0),
            next_token: AtomicU64::new(1),
            broker,
            pending: Mutex::new(Vec::new()),
            retiring: AtomicBool::new(false),
            snapshot: Mutex::new(None),
        }
    }

    /// An empty daemon for tests: nothing recorded on disk.
    #[cfg(test)]
    pub(super) fn in_memory() -> Self {
        Self::with_broker(Broker::default())
    }

    pub(super) fn broker(&self) -> &Broker {
        &self.broker
    }

    // ---- agents ----

    pub(super) fn get(&self, id: &str) -> Option<Arc<Agent>> {
        self.agents.locked().get(id).cloned()
    }

    pub(super) fn contains(&self, id: &str) -> bool {
        self.agents.locked().contains_key(id)
    }

    /// The agents for which `keep` holds, exited ones included, in no particular order.
    pub(super) fn agents_where(&self, keep: impl Fn(&Agent) -> bool) -> Vec<Arc<Agent>> {
        self.agents.locked().values().filter(|a| keep(a)).cloned().collect()
    }

    pub(super) fn has_agents(&self) -> bool {
        !self.agents.locked().is_empty()
    }

    pub(super) fn peers(&self) -> Vec<Peer> {
        self.agents
            .locked()
            .values()
            .map(|a| Peer { id: a.id.clone(), name: a.name.clone(), shown: a.shown_name(), parent: a.parent.clone(), exited: a.exited() })
            .collect()
    }

    /// Every agent's session, oldest first. The agents lock is let go before they're built:
    /// building one reads files and the screen.
    pub(super) fn sessions(&self) -> Vec<proto::Session> {
        let agents: Vec<Arc<Agent>> = self.agents.locked().values().cloned().collect();
        let now = now_ms();
        let mut list: Vec<_> = agents.iter().map(|a| a.session(now)).collect();
        list.sort_by_key(|s| s.started);
        list
    }

    /// [`State::sessions`] as the line `watch` sends, made at most once per `max_age` however
    /// many connections watch: one made more recently is shared. Only this line, not `list`, has
    /// the messages just sent.
    pub(super) fn sessions_line(&self, max_age: Duration) -> io::Result<Arc<str>> {
        // Held while building: watchers arriving meanwhile wait for this one.
        let mut snapshot = self.snapshot.locked();
        if let Some((at, line)) = snapshot.as_ref()
            && at.elapsed() < max_age
        {
            return Ok(line.clone());
        }
        let response = proto::Response { mail: self.broker.recent_mail(), ..proto::Response::sessions(self.sessions()) };
        let line: Arc<str> = serde_json::to_string(&response).map_err(io::Error::other)?.into();
        *snapshot = Some((Instant::now(), line.clone()));
        Ok(line)
    }

    /// Start an agent as `id` with `start`, unless the daemon is retiring. The agents stay
    /// locked from before it starts until it's on the list: what it runs first (`nex-host
    /// send`, `done`) must find it there, or it's taken for someone at a shell.
    pub(super) fn start(&self, id: String, start: impl FnOnce() -> io::Result<Arc<Agent>>) -> io::Result<()> {
        let mut agents = self.agents.locked();
        if self.retiring() {
            return Err(io::Error::other(proto::RESTARTING));
        }
        let a = start()?;
        agents.insert(id, a);
        Ok(())
    }

    /// Drop a session, and its mail with it.
    pub(super) fn remove(&self, id: &str) {
        self.agents.locked().remove(id);
        self.broker.forget(id);
    }

    // ---- messages waiting to be typed in ----

    /// Type `text` into agent `id` once it can take it.
    pub(super) fn queue(&self, id: &str, text: String) {
        self.pending.locked().push((id.to_string(), text));
    }

    /// Everything waiting to be typed in, oldest first, leaving nothing behind.
    pub(super) fn take_pending(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.pending.locked())
    }

    /// Put back what [`State::take_pending`] took and couldn't type in yet, ahead of anything
    /// queued meanwhile.
    pub(super) fn requeue(&self, still: Vec<(String, String)>) {
        self.pending.locked().splice(0..0, still);
    }

    // ---- connections and tokens ----

    pub(super) fn connected(&self) {
        self.clients.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn disconnected(&self) {
        self.clients.fetch_sub(1, Ordering::Relaxed);
    }

    pub(super) fn clients(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }

    /// A number no attachment has had (and, for ids, some noise).
    pub(super) fn next_token(&self) -> u64 {
        self.next_token.fetch_add(1, Ordering::Relaxed)
    }

    // ---- retiring ----

    pub(super) fn retiring(&self) -> bool {
        self.retiring.load(Ordering::Relaxed)
    }

    /// Whether nothing runs: no agent (one that exited doesn't count) and no `recv` waiting.
    pub(super) fn idle(&self) -> bool {
        Self::idle_in(&self.agents.locked(), &self.broker)
    }

    fn idle_in(agents: &HashMap<String, Arc<Agent>>, broker: &Broker) -> bool {
        !agents.values().any(|a| !a.exited()) && !broker.waiting()
    }

    /// Start retiring if nothing runs, under the agents lock that [`State::start`] takes too:
    /// once this is set, nothing starts. Whether it did.
    pub(super) fn retire_if_idle(&self) -> bool {
        let agents = self.agents.locked();
        if !Self::idle_in(&agents, &self.broker) {
            return false;
        }
        self.retiring.store(true, Ordering::Relaxed);
        true
    }

    /// Retiring from the start, for tests.
    #[cfg(test)]
    pub(super) fn set_retiring(&self) {
        self.retiring.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use nex_host::proto::{MessageKind, Payload};
    use nex_host::testing::msg;

    use super::*;
    use crate::daemon::testing::{kill_all, start, state as shared_state};

    fn line_of(state: &State) -> String {
        serde_json::to_string(&proto::Response::sessions(state.sessions())).unwrap()
    }

    #[test]
    fn what_could_not_be_typed_in_goes_back_ahead_of_newer() {
        let state = State::in_memory();
        state.queue("a", "one".into());
        state.queue("b", "two".into());
        let taken = state.take_pending();
        assert_eq!(taken, [("a".to_string(), "one".to_string()), ("b".into(), "two".into())]);
        assert!(state.take_pending().is_empty(), "taking leaves nothing behind");
        state.queue("c", "three".into());
        state.requeue(vec![taken[1].clone()]);
        assert_eq!(state.take_pending(), [("b".to_string(), "two".to_string()), ("c".into(), "three".into())]);
    }

    #[test]
    fn an_empty_daemon_is_idle_and_retires() {
        let state = State::in_memory();
        assert!(state.idle() && !state.retiring());
        assert!(state.retire_if_idle());
        assert!(state.retiring());
        let e = state.start("a1".into(), || unreachable!("nothing starts once retiring")).unwrap_err();
        assert_eq!(e.to_string(), proto::RESTARTING);
        assert!(!state.has_agents());
    }

    #[test]
    fn sessions_come_oldest_first() {
        let state = shared_state();
        start(&state, "a1", "one", &["sleep", "30"], None);
        std::thread::sleep(Duration::from_millis(5));
        start(&state, "a2", "two", &["sleep", "30"], None);
        let ids: Vec<_> = state.sessions().into_iter().map(|s| s.id).collect();
        kill_all(&state);
        assert_eq!(ids, ["a1", "a2"]);
    }

    #[test]
    fn watchers_share_one_line() {
        let state = State::in_memory();
        let minute = Duration::from_secs(60);
        let (a, b) = (state.sessions_line(minute).unwrap(), state.sessions_line(minute).unwrap());
        assert!(Arc::ptr_eq(&a, &b));
        let (c, d) = (state.sessions_line(Duration::ZERO).unwrap(), state.sessions_line(Duration::ZERO).unwrap());
        assert!(!Arc::ptr_eq(&c, &d));
        assert_eq!(c, d);
        assert_eq!(*c, *line_of(&state));
    }

    #[test]
    fn a_new_agent_shows_once_the_line_is_old() {
        let state = shared_state();
        let minute = Duration::from_secs(60);
        let empty = state.sessions_line(minute).unwrap();
        start(&state, "a1", "one", &["sleep", "30"], None);
        let shared = state.sessions_line(minute).unwrap();
        let fresh = state.sessions_line(Duration::ZERO).unwrap();
        kill_all(&state);
        assert_eq!(shared, empty);
        assert!(!shared.contains("\"a1\""));
        assert!(fresh.contains("\"a1\""));
    }

    #[test]
    fn sessions_dont_hold_the_agents_lock() {
        let state = shared_state();
        let a = start(&state, "a1", "one", &["sleep", "30"], None);
        // Hold its probe, so building its session blocks while `sessions()` runs.
        let probe = a.probe.locked();
        let other = state.clone();
        let lister = std::thread::spawn(move || other.sessions().len());
        std::thread::sleep(Duration::from_millis(100));
        assert!(!lister.is_finished(), "the lister is waiting on the probe");
        // Meanwhile the agents can be looked at: the lister doesn't hold them.
        let (tx, rx) = std::sync::mpsc::channel();
        let looker = state.clone();
        std::thread::spawn(move || tx.send(looker.get("a1").is_some()));
        let seen = rx.recv_timeout(Duration::from_secs(2));
        drop(probe);
        let listed = lister.join();
        kill_all(&state);
        assert_eq!(seen, Ok(true), "the agents were locked while a session was built");
        assert_eq!(listed.expect("listing finished"), 1);
    }

    #[test]
    fn tokens_are_never_reused() {
        let state = State::in_memory();
        let (a, b) = (state.next_token(), state.next_token());
        assert_ne!(a, b);
    }

    #[test]
    fn the_watch_line_says_what_was_just_sent_but_not_its_text() {
        let state = State::in_memory();
        assert!(!state.sessions_line(Duration::ZERO).unwrap().contains("\"mail\""));
        let mut note = msg("m1", "a1b2c3d4", "b7c1d2e3", MessageKind::Note);
        note.payload = Payload::text("only the recipient reads this");
        state.broker().post(note);
        let line = state.sessions_line(Duration::ZERO).unwrap();
        let mail = serde_json::from_str::<proto::Response>(&line).unwrap().mail;
        let sent: Vec<_> = mail.iter().map(|s| (s.id.as_str(), s.from.as_str(), s.to.as_str(), s.kind)).collect();
        assert_eq!(sent, [("m1", "a1b2c3d4", "b7c1d2e3", MessageKind::Note)]);
        assert!(!line.contains("only the recipient reads this") && !line.contains("\"body\""), "{line}");
    }
}
