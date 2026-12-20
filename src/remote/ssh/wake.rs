//! The runtime russh runs on, the connections that are up, and the check of each of them
//! after the device wakes ([`woke`]). Dropping a connection sends its goodbye without waiting.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use nex_host::util::Locked;
use russh::client::Handle;

use super::connect::Checker;

/// How long a dropped connection's goodbye may wait for room in the queue.
const GOODBYE_WAIT: Duration = Duration::from_secs(3);
/// How long a connection has to answer the check [`woke`] makes.
pub(super) const WAKE_PING: Duration = Duration::from_secs(3);
/// [`woke`] checks the connections at most this often (resume and focus both call it).
const WAKE_DEBOUNCE: Duration = Duration::from_secs(2);

/// The runtime russh runs on: two threads, started on first use.
pub(super) fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("ssh").enable_all().build().expect("starting the ssh runtime")
    })
}

/// The connections that are up, for [`woke`] to check.
pub(super) fn live() -> &'static Mutex<Vec<Weak<Live>>> {
    static LIVE: OnceLock<Mutex<Vec<Weak<Live>>>> = OnceLock::new();
    LIVE.get_or_init(Mutex::default)
}

/// How many wakes there have been, and when the last one was.
type Wakes = (Mutex<(u64, Option<Instant>)>, Condvar);

/// Counts wakes, for [`wait_for_wake`]; and when the last one was.
fn wakes() -> &'static Wakes {
    static WAKES: OnceLock<Wakes> = OnceLock::new();
    WAKES.get_or_init(Default::default)
}

/// The app came back (the phone woke, the window got focus): check every connection with a
/// ping, end the ones that don't answer (their panes then reconnect), and cut short any
/// wait between tries to reach a host ([`wait_for_wake`]). Returns at once.
pub fn woke() {
    let (lock, cv) = wakes();
    {
        let mut w = lock.locked();
        if w.1.is_some_and(|t| t.elapsed() < WAKE_DEBOUNCE) {
            return;
        }
        *w = (w.0.wrapping_add(1), Some(Instant::now()));
        cv.notify_all();
    }
    let clients: Vec<Arc<Live>> = {
        let mut live = live().locked();
        live.retain(|c| c.strong_count() > 0);
        live.iter().filter_map(Weak::upgrade).collect()
    };
    // No connections, no runtime to start (a desktop window that never connected itself).
    for c in clients {
        // From here on, the check notices any channel that falls behind.
        c.backlog.start_check();
        runtime().spawn(async move {
            let answered = tokio::time::timeout(WAKE_PING, c.handle().send_ping()).await;
            // A ping also "returns" when the session ended under it: check that too.
            let answered = matches!(answered, Ok(Ok(()))) && !c.handle().is_closed();
            if answered {
                return;
            }
            // One with a channel whose reader was far behind during the check couldn't answer
            // (russh wasn't reading it): it's left to its keepalives, which end it if it's
            // gone, instead of failing what it was busy with here.
            if !c.handle().is_closed() && c.backlog.busy() {
                eprintln!("nex: a busy connection didn't answer after the sleep; leaving it to its keepalives");
                return;
            }
            eprintln!("nex: a connection didn't survive the sleep; reconnecting");
            c.kill();
        });
    }
}

/// The current wake count, to pass to [`wait_for_wake`].
// Remote panes (their only user) open on unix only.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn wake_count() -> u64 {
    wakes().0.locked().0
}

/// The app woke (see [`woke`]) within `within`.
// Remote panes (their only user) open on unix only.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn woke_within(within: Duration) -> bool {
    wakes().0.locked().1.is_some_and(|t| t.elapsed() < within)
}

/// Sleep for `d`, or until the app wakes after `seen` (a [`wake_count`]). True if it woke.
// Remote panes (their only user) open on unix only.
#[cfg_attr(not(unix), allow(dead_code))]
pub fn wait_for_wake(seen: u64, d: Duration) -> bool {
    let (lock, cv) = wakes();
    let guard = lock.locked();
    let (guard, _) = cv.wait_timeout_while(guard, d, |w| w.0 == seen).unwrap_or_else(|e| e.into_inner());
    guard.0 != seen
}

/// A connection, as [`woke`] sees it.
pub(super) struct Live {
    /// Taken only by `Drop`, to say goodbye with it.
    handle: Option<Handle<Checker>>,
    /// Found dead by [`woke`]: treated as closed, and its commands are ended.
    pub(super) dead: AtomicBool,
    pub(super) killed: tokio::sync::watch::Sender<bool>,
    /// Its channels whose readers are far behind (see `channel.rs`).
    pub(super) backlog: Arc<Backlog>,
}

/// A connection's channels whose readers are more than their budget behind. While one is,
/// russh doesn't read the connection, so a ping goes unanswered however alive it is.
#[derive(Default)]
pub(super) struct Backlog {
    /// How many are behind now.
    now: AtomicUsize,
    /// One was, at some point since the last check began.
    since_check: AtomicBool,
}

impl Backlog {
    /// A channel fell behind.
    pub(super) fn waiting(&self) {
        self.now.fetch_add(1, Ordering::Relaxed);
        self.since_check.store(true, Ordering::Relaxed);
    }

    /// A channel that had fallen behind caught up (or ended).
    pub(super) fn caught_up(&self) {
        self.now.fetch_sub(1, Ordering::Relaxed);
    }

    /// A wake check begins: only what happens from now on counts for it.
    fn start_check(&self) {
        self.since_check.store(false, Ordering::Relaxed);
    }

    /// A channel was behind at some point during the check, or still is: an unanswered ping
    /// says nothing about the connection then.
    fn busy(&self) -> bool {
        self.since_check.load(Ordering::Relaxed) || self.now.load(Ordering::Relaxed) > 0
    }
}

impl Live {
    pub(super) fn new(handle: Handle<Checker>) -> Self {
        Live { handle: Some(handle), dead: AtomicBool::new(false), killed: tokio::sync::watch::Sender::new(false), backlog: Arc::default() }
    }

    pub(super) fn handle(&self) -> &Handle<Checker> {
        self.handle.as_ref().expect("the handle is only taken when the connection is dropped")
    }

    fn kill(&self) {
        self.dead.store(true, Ordering::Relaxed);
        self.killed.send_replace(true);
    }
}

/// Poll `f` once, without waiting and without a runtime: whether it finished. Queuing the
/// goodbye on a connection whose queue has room finishes at once.
fn finished_now<F: std::future::Future>(f: F) -> bool {
    let mut f = std::pin::pin!(f);
    f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())).is_ready()
}

/// What says goodbye on a connection: the russh handle, or a stand-in in tests.
trait Farewell: Send + 'static {
    fn say(&self) -> impl std::future::Future<Output = ()> + Send;
}

impl Farewell for Handle<Checker> {
    async fn say(&self) {
        let _ = self.disconnect(russh::Disconnect::ByApplication, "", "en").await;
    }
}

/// Say goodbye on `connection` without waiting: queued at once if the queue has room (no task
/// needed), else by a task on the ssh runtime that gives up after [`GOODBYE_WAIT`].
fn say_goodbye<C: Farewell>(connection: C) {
    if finished_now(connection.say()) {
        return;
    }
    runtime().spawn(async move {
        let _ = tokio::time::timeout(GOODBYE_WAIT, connection.say()).await;
    });
}

impl Drop for Live {
    fn drop(&mut self) {
        // Nobody is listening at the other end of a dead one: saying goodbye would only wait.
        if self.dead.load(Ordering::Relaxed) {
            return;
        }
        let Some(handle) = self.handle.take() else { return };
        // Nothing here waits, so the caller (often the UI thread) never blocks, and it is safe
        // inside the runtime too.
        say_goodbye(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A channel that fell behind during the check, even one that caught up before it ended,
    /// keeps the connection from being judged by its ping; one that fell behind before the
    /// check began and caught up doesn't.
    #[test]
    fn a_backlog_during_the_check_counts_even_if_it_caught_up() {
        let b = Backlog::default();
        b.waiting();
        b.caught_up();
        b.start_check();
        assert!(!b.busy(), "caught up before the check began");
        b.waiting();
        assert!(b.busy());
        b.caught_up();
        assert!(b.busy(), "behind during the check, though caught up by its end");
        b.start_check();
        assert!(!b.busy());
        b.waiting();
        b.start_check();
        assert!(b.busy(), "still behind when the check began");
    }

    #[test]
    fn a_goodbye_with_room_is_queued_and_still_delivered() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        assert!(finished_now(tx.send(7)));
        drop(tx);
        assert_eq!(rx.blocking_recv(), Some(7), "delivered though the sender is gone");
    }

    #[test]
    fn a_goodbye_to_a_full_queue_does_not_wait() {
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        tx.try_send(1).unwrap();
        let start = Instant::now();
        assert!(!finished_now(tx.send(2)));
        assert!(start.elapsed() < Duration::from_millis(50), "polled once, no waiting");
    }

    #[test]
    fn a_goodbye_to_a_closed_connection_has_nothing_to_wait_for() {
        let (tx, rx) = tokio::sync::mpsc::channel::<u8>(1);
        drop(rx);
        assert!(finished_now(tx.send(1)));
    }

    #[test]
    fn a_goodbye_inside_the_runtime_is_fine() {
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        assert!(runtime().block_on(async { finished_now(tx.send(1)) }));
    }

    impl Farewell for tokio::sync::mpsc::Sender<u8> {
        async fn say(&self) {
            let _ = self.send(2).await;
        }
    }

    #[test]
    fn a_full_queue_still_says_goodbye() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        tx.try_send(1).unwrap();
        let start = Instant::now();
        say_goodbye(tx);
        assert!(start.elapsed() < Duration::from_millis(50), "returned without waiting");
        let got = runtime().block_on(async {
            let first = rx.recv().await;
            let second = tokio::time::timeout(Duration::from_secs(2), rx.recv()).await;
            (first, second)
        });
        assert_eq!(got.0, Some(1));
        assert_eq!(got.1, Ok(Some(2)), "delivered once the queue drained");
    }
}
