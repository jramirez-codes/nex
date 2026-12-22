//! Answers for `send` and `recv`.

use std::sync::Arc;
use std::time::Duration;

use nex_host::proto::{self, MessageKind, Payload, Response, USER};

use crate::daemon::broker::{self, Filter};
use crate::daemon::mail::{Draft, post};
use crate::daemon::state::State;

/// The longest a `recv` waits.
const RECV_MAX_MS: u64 = 3600 * 1000;

/// Post a message, answering with its ids and anything to note about the delivery.
pub(super) fn send(state: &Arc<State>, from: Option<String>, to: String, kind: MessageKind, payload: Payload, force: bool) -> Response {
    match post(state, Draft { from, to, kind, payload }, force) {
        Ok((ids, notes)) => {
            let r = Response::ok().with_id(ids.join(","));
            if notes.is_empty() { r } else { r.with_text(notes.join("\n")) }
        }
        Err(e) => Response::error(e),
    }
}

/// Wait for mail to `me` that fits, and take it from the mailbox.
pub(super) fn recv(
    state: &State,
    me: Option<String>,
    from: Option<String>,
    reply_to: Option<String>,
    kind: Option<MessageKind>,
    timeout_ms: Option<u64>,
    max: Option<u32>,
) -> Response {
    let me = me.filter(|m| state.get(m).is_some()).unwrap_or_else(|| USER.into());
    // Exited agents count: one that ended without reporting still sends its `done`.
    // One forgotten since is matched on the id given.
    let from = from.map(|f| broker::lookup(&state.peers(), Some(&me), &f).unwrap_or(f));
    let filter = Filter { from, reply_to, kind };
    let timeout = Duration::from_millis(timeout_ms.unwrap_or(proto::RECV_DEFAULT_MS).min(RECV_MAX_MS));
    // No `max`: one message, since an old client keeps only the first of an answer.
    let max = max.map_or(1, |n| n.clamp(1, proto::RECV_BATCH_MAX)) as usize;
    let batch = state.broker().take_all(&me, &filter, timeout, max);
    if batch.is_empty() { Response::error(proto::TIMED_OUT) } else { Response::ok().with_messages(batch) }
}
