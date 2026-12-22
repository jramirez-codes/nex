//! One request to a host's nex-host, with a time limit, and the hosts left alone because a
//! request to them is still running past it.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use nex_host::proto::{self, Request, Response};

use crate::project_notes::store::Host;
use crate::remote::{self, SshTarget};

/// Send `request` to `host`'s nex-host. A host that can't be reached is `NotConnected`; a
/// failed answer is its error (see `note_error`). One that doesn't answer in [`ASK_TIMEOUT`]
/// is `TimedOut`, and until that call ends on its own (its ssh gives up) the host is asked
/// nothing more: every request meanwhile is `TimedOut` at once, so a hung host never piles up
/// threads and ssh processes, one per listing and save retry.
pub(super) fn ask(host: &Host, request: Request) -> io::Result<Response> {
    let name = host.target.host();
    let waiting = || io::Error::new(io::ErrorKind::TimedOut, format!("Not connected to {name}: no answer in {} s", ASK_TIMEOUT.as_secs()));
    if is_stuck(&host.target) {
        return Err(waiting());
    }
    let reach = host.clone();
    let answer = with_timeout(host.target.clone(), move || remote::host::ask(reach.reach(), &request), ASK_TIMEOUT).ok_or_else(waiting)?;
    let response = answer.map_err(|e| io::Error::new(io::ErrorKind::NotConnected, format!("Not connected to {name}: {e}")))?;
    checked(response)
}

/// The longest nex waits for a host's answer to one request. A host whose ssh hangs would
/// otherwise hold its listing job (and a note pane's save) until ssh gave up, if ever.
const ASK_TIMEOUT: Duration = Duration::from_secs(20);

/// The requests that outlived [`ASK_TIMEOUT`] and still run, each as (its call's number, its
/// host, when it was given up on). A host with one is asked nothing more until it ends, or
/// for [`STUCK_FOR`] at most: a call that never returns (an ssh with no timeout of its own)
/// then leaves at most one more thread behind per host every [`STUCK_FOR`], rather than
/// shutting the host's notes out for the rest of the session.
pub(super) static STUCK: Mutex<Vec<(u64, SshTarget, Instant)>> = Mutex::new(Vec::new());

/// How long a host with a call given up on is left alone (see [`STUCK`]).
pub(super) const STUCK_FOR: Duration = Duration::from_secs(120);

/// The number of the next call [`with_timeout`] makes (to tell its entry in [`STUCK`] apart).
static CALLS: AtomicU64 = AtomicU64::new(0);

/// Whether `target` has a request still running past its time (see [`STUCK`]). Entries past
/// [`STUCK_FOR`] are dropped.
pub(super) fn is_stuck(target: &SshTarget) -> bool {
    let mut stuck = STUCK.lock().unwrap_or_else(PoisonError::into_inner);
    stuck.retain(|(_, _, since)| since.elapsed() < STUCK_FOR);
    stuck.iter().any(|(_, t, _)| t == target)
}

/// How a call [`with_timeout`] runs stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Call {
    Running,
    /// Its caller gave up waiting: its host is in [`STUCK`] until it ends.
    Abandoned,
    Done,
}

/// What `f` (a request to host `target`) returns, run on a thread of its own, or `None` when
/// it hasn't returned within `limit`. Then `target` is [`STUCK`] until `f` returns, when its
/// thread takes it out again.
pub(super) fn with_timeout<T: Send + 'static>(target: SshTarget, f: impl FnOnce() -> T + Send + 'static, limit: Duration) -> Option<T> {
    let (tx, rx) = mpsc::channel();
    let call = Arc::new(Mutex::new(Call::Running));
    let theirs = Arc::clone(&call);
    let number = CALLS.fetch_add(1, Ordering::Relaxed);
    std::thread::Builder::new()
        .name("nex-notes-ask".into())
        .spawn(move || {
            let answer = f();
            let mut call = theirs.lock().unwrap_or_else(PoisonError::into_inner);
            if *call == Call::Abandoned {
                STUCK.lock().unwrap_or_else(PoisonError::into_inner).retain(|(n, _, _)| *n != number);
            }
            *call = Call::Done;
            let _ = tx.send(answer);
        })
        .ok()?;
    if let Ok(answer) = rx.recv_timeout(limit) {
        return Some(answer);
    }
    // Under the call's lock, so its thread, if it ends now, either was in time or sees this.
    let mut state = call.lock().unwrap_or_else(PoisonError::into_inner);
    if *state == Call::Done {
        drop(state);
        return rx.recv().ok();
    }
    *state = Call::Abandoned;
    STUCK.lock().unwrap_or_else(PoisonError::into_inner).push((number, target, Instant::now()));
    None
}

/// `response` when it's ok, else its error as an `io::Error` (`failed` when it gave no text).
pub(super) fn checked(response: Response) -> io::Result<Response> {
    if response.ok { Ok(response) } else { Err(proto::note_error(response.error.as_deref().unwrap_or("failed"))) }
}
