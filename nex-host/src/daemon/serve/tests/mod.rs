//! Tests of one connection: the helpers the others share, and the general ones.

mod messages;
mod notes;

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

use nex_host::proto::Failure;

use super::*;
use crate::daemon::testing::{WAIT, kill_all, start, start_kind, state, wait_for};

fn recv(me: &str) -> Request {
    Request::Recv { me: Some(me.into()), from: None, reply_to: None, kind: None, timeout_ms: Some(10), max: None }
}

#[test]
fn version_is_answered_with_the_version_line() {
    let r = answer(&state(), Request::Version);
    assert!(r.ok);
    assert_eq!(r.text, Some(own_version()));
}

#[test]
fn launch_and_spawn_wait_while_retiring() {
    let state = state();
    state.set_retiring();
    let launch = Request::Launch {
        argv: vec!["sleep".into(), "30".into()],
        kind: None,
        name: None,
        cwd: None,
        cols: None,
        rows: None,
        env: None,
        parent: None,
    };
    let spawn = Request::Spawn {
        name: "helper".into(),
        kind: None,
        argv: Vec::new(),
        cwd: None,
        env: None,
        parent: None,
        role: None,
        task: "nothing".into(),
    };
    for request in [launch, spawn] {
        let r = answer(&state, request);
        assert_eq!(r.error.as_deref(), Some(proto::RESTARTING));
        assert_eq!(r.failure(), Some(Failure::Restarting));
    }
    assert!(answer(&state, Request::List).ok);
}

#[test]
fn read_kill_and_forget_an_unknown_session() {
    let state = state();
    let id = || "nope".to_string();
    for request in [Request::Read { id: id(), lines: None }, Request::Kill { id: id() }, Request::Forget { id: id() }] {
        assert_eq!(answer(&state, request).error.as_deref(), Some("no session nope"));
    }
    let agent = start(&state, "a1", "sleeper", &["sleep", "30"], None);
    let r = answer(&state, Request::Forget { id: "a1".into() });
    assert_eq!(r.error.as_deref(), Some("it's still running: kill it first"));
    assert!(answer(&state, Request::Kill { id: "a1".into() }).ok);
    wait_for("the killed agent to exit", WAIT, || agent.exited());
    kill_all(&state);
}

#[test]
fn a_kind_or_verdict_this_daemon_doesnt_know_is_a_bad_request() {
    let state = state();
    start_kind(&state, "p1", "pipeline", &["sleep", "30"], None, proto::PIPELINE_KIND);
    let line = |l: &str| answer(&state, serde_json::from_str(l).unwrap());
    let kind = line(r#"{"op":"send","to":"p1","kind":"handoff","body":"x"}"#);
    let verdict = line(r#"{"op":"send","to":"p1","kind":"done","body":"x","verdict":"maybe"}"#);
    let taken = line(r#"{"op":"recv","me":"p1","kind":"handoff","timeout_ms":10}"#);
    let nothing = answer(&state, recv("p1"));
    kill_all(&state);
    assert_eq!(kind.error.as_deref(), Some("bad request: unknown message kind"));
    assert_eq!(verdict.error.as_deref(), Some("bad request: unknown verdict"));
    assert_eq!(taken.error.as_deref(), Some("bad request: unknown message kind"));
    assert_eq!(kind.failure(), Some(Failure::BadRequest));
    assert_eq!(nothing.error.as_deref(), Some(proto::TIMED_OUT), "nothing was delivered");
}

#[test]
fn a_bad_line_is_a_bad_request() {
    let state = state();
    let (mut client, server) = UnixStream::pair().unwrap();
    client.set_read_timeout(Some(WAIT)).unwrap();
    let served = std::thread::spawn(move || serve(&state, server));
    client.write_all(b"{\"op\":\"nope\"}\n").unwrap();
    let mut line = String::new();
    BufReader::new(client).read_line(&mut line).unwrap();
    assert!(line.starts_with(r#"{"ok":false,"error":"bad request: "#), "{line}");
    served.join().unwrap().unwrap();
}
