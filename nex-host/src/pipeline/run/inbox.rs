//! The run's mail: one thread waiting in the daemon, and what it took but the run never
//! handled going back to the mailbox.

use std::io;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nex_host::proto::{Message, MessageKind, Payload};

use crate::client;
use crate::util::Locked;

use super::{known_verdict, message_body};

/// How long the inbox's one `recv` waits in the daemon before it asks again: also how long
/// its thread can outlive the run.
const INBOX_WAIT: Duration = Duration::from_secs(30);

/// The run's messages as they come, taken by a thread that waits in the daemon (`recv`), so
/// the loop doesn't ask every second. Each `recv` takes everything waiting, so a burst of
/// reports is one round trip. When the run stops listening (the inbox is dropped,
/// on Enter or an error) nothing it took is lost: what's still queued, and whatever the
/// thread's last `recv` takes after that, goes back to the run's mailbox (see [`repost`]).
pub(super) struct Inbox {
    rx: Receiver<io::Result<Message>>,
    /// Set when the run stops listening; checked under the lock before each hand-over, so
    /// after it's set nothing more reaches `rx`.
    stopped: Arc<Mutex<bool>>,
    me: Option<String>,
}

impl Inbox {
    pub(super) fn start(me: Option<String>) -> Inbox {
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
    pub(super) fn next(&self, wait: Duration) -> io::Result<Option<Message>> {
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
/// have taken it (see [`outcome`](super::outcome)): sent on as `unknown`, no daemon would take it.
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

#[cfg(test)]
mod tests {
    use super::super::tests::message;
    use super::*;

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
}
