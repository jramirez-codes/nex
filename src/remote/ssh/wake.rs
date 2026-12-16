//! The runtime russh runs on, the connections that are up, and the check of each of them
//! after the device wakes ([`woke`]).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use nex_host::util::Locked;
use russh::client::Handle;

use super::connect::Checker;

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
        runtime().spawn(async move {
            let answered = tokio::time::timeout(WAKE_PING, c.handle.send_ping()).await;
            // A ping also "returns" when the session ended under it: check that too.
            let answered = matches!(answered, Ok(Ok(()))) && !c.handle.is_closed();
            if answered {
                return;
            }
            // One busy with a download its reader lags behind can't answer: it's left to its
            // keepalives, which end it if it's gone, instead of failing the download here.
            if !c.handle.is_closed() && c.backed_up.load(Ordering::Relaxed) > 0 {
                eprintln!("nex: a connection busy with a download didn't answer after the sleep; leaving it to its keepalives");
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
    pub(super) handle: Handle<Checker>,
    /// Found dead by [`woke`]: treated as closed, and its commands are ended.
    pub(super) dead: AtomicBool,
    pub(super) killed: tokio::sync::watch::Sender<bool>,
    /// How many of its held channels (downloads) are waiting for their reader. While one is,
    /// russh doesn't read the connection, so a ping goes unanswered however alive it is.
    pub(super) backed_up: Arc<AtomicUsize>,
}

impl Live {
    fn kill(&self) {
        self.dead.store(true, Ordering::Relaxed);
        self.killed.send_replace(true);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // Nobody is listening at the other end of a dead one: saying goodbye would only wait.
        // And blocking on the runtime from one of its own tasks (a wake check that held the
        // last reference) would panic: the connection just closes without a goodbye then.
        if self.dead.load(Ordering::Relaxed) || tokio::runtime::Handle::try_current().is_ok() {
            return;
        }
        let handle = &self.handle;
        let _ = runtime().block_on(async { tokio::time::timeout(WAKE_PING, handle.disconnect(russh::Disconnect::ByApplication, "", "en")).await });
    }
}
