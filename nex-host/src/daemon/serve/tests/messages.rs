//! `send` and `recv`, batches among them.

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Instant;

use nex_host::proto::{MessageKind, Payload};

use super::*;

#[test]
fn recv_with_nothing_times_out() {
    let r = answer(&state(), recv("nobody"));
    assert_eq!(r.error, Some(proto::TIMED_OUT.into()));
}

#[test]
fn send_answers_with_the_message_id() {
    let state = state();
    // A pipeline takes its mail by `recv`: nothing is typed in, so there's nothing to note.
    start_kind(&state, "p1", "pipeline", &["sleep", "30"], None, proto::PIPELINE_KIND);
    let note = Request::Send {
        from: None,
        to: "p1".into(),
        kind: MessageKind::Note,
        payload: Payload { body: "hello".into(), ..Payload::default() },
        force: false,
    };
    let sent = answer(&state, note);
    let got = answer(&state, recv("p1"));
    kill_all(&state);
    assert!(sent.ok);
    assert!(sent.id.as_deref().is_some_and(|id| id.starts_with('m')));
    assert_eq!(sent.text, None);
    assert_eq!(got.messages.and_then(|m| m.into_iter().next()).map(|m| m.id), sent.id);
}

fn recv_max(max: Option<u32>) -> Request {
    Request::Recv { me: Some("p1".into()), from: None, reply_to: None, kind: None, timeout_ms: Some(10), max }
}

/// A pipeline agent `p1` with `n` notes (m ids from the broker) waiting, their ids in send order.
fn with_notes(state: &Arc<State>, n: usize) -> Vec<String> {
    start_kind(state, "p1", "pipeline", &["sleep", "30"], None, proto::PIPELINE_KIND);
    (0..n)
        .map(|i| {
            let note = Request::Send {
                from: None,
                to: "p1".into(),
                kind: MessageKind::Note,
                payload: Payload { body: format!("n{i}"), ..Payload::default() },
                force: false,
            };
            answer(state, note).id.unwrap()
        })
        .collect()
}

fn ids(r: Response) -> Vec<String> {
    r.messages.unwrap_or_default().into_iter().map(|m| m.id).collect()
}

#[test]
fn recv_with_max_answers_everything_waiting_in_send_order() {
    let state = state();
    let sent = with_notes(&state, 3);
    let got = ids(answer(&state, recv_max(Some(proto::RECV_BATCH_MAX))));
    let more = answer(&state, recv_max(Some(proto::RECV_BATCH_MAX)));
    kill_all(&state);
    assert_eq!(got, sent);
    assert_eq!(more.error, Some(proto::TIMED_OUT.into()));
}

#[test]
fn recv_without_max_answers_exactly_one() {
    let state = state();
    let sent = with_notes(&state, 2);
    let first = ids(answer(&state, recv_max(None)));
    let second = ids(answer(&state, recv_max(None)));
    kill_all(&state);
    assert_eq!(first, sent[..1]);
    assert_eq!(second, sent[1..]);
}

#[test]
fn recv_with_max_zero_answers_one() {
    let state = state();
    let sent = with_notes(&state, 2);
    let got = ids(answer(&state, recv_max(Some(0))));
    kill_all(&state);
    assert_eq!(got, sent[..1]);
}

#[test]
#[ignore = "measures; run with --ignored --nocapture"]
fn measure_recv_batch_vs_one_by_one() {
    let one_by_one = |state: &Arc<State>| {
        let t = Instant::now();
        let mut answers = 0;
        while !ids(answer(state, recv_max(None))).is_empty() {
            answers += 1;
        }
        (t.elapsed(), answers)
    };
    let state = state();
    with_notes(&state, 200);
    let (single, singles) = one_by_one(&state);
    kill_all(&state);
    let state = crate::daemon::testing::state();
    with_notes(&state, 200);
    let t = Instant::now();
    let mut batches = 0;
    while !ids(answer(&state, recv_max(Some(proto::RECV_BATCH_MAX)))).is_empty() {
        batches += 1;
    }
    let batched = t.elapsed();
    kill_all(&state);
    println!("200 notes: one by one {single:?} in {singles} answers; batched {batched:?} in {batches} answers");
}

#[test]
fn a_batch_the_client_never_got_goes_back_to_the_front_of_the_mailbox() {
    let state = state();
    let sent = with_notes(&state, 3);
    let (client, server) = UnixStream::pair().unwrap();
    let mut line = serde_json::to_vec(&recv_max(Some(proto::RECV_BATCH_MAX))).unwrap();
    line.push(b'\n');
    // The client asks, then is gone before the answer: the write fails.
    (&client).write_all(&line).unwrap();
    client.shutdown(std::net::Shutdown::Both).unwrap();
    drop(client);
    let served = serve(&state, server);
    let again = ids(answer(&state, recv_max(Some(proto::RECV_BATCH_MAX))));
    kill_all(&state);
    assert!(served.is_err(), "the answer couldn't be written");
    assert_eq!(again, sent, "every message back, in order");
}
