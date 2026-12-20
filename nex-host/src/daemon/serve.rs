//! One connection. `serve` reads its request line and sends back what `answer` gives for a
//! one-shot request, or runs the stream that `watch` or `attach` turns the connection into.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nex_host::paths;
use nex_host::proto::{self, MessageKind, Payload, Request, Response, USER, Verdict};

use crate::daemon::agent::{self, Agent, Spec};
use crate::daemon::broker::{self, Filter};
use crate::daemon::lifecycle::{Hire, launch, spawn};
use crate::daemon::mail::{Draft, post};
use crate::daemon::new_id;
use crate::daemon::retire::own_version;
use crate::daemon::state::State;

/// How often `watch` looks for changes.
const WATCH_TICK: Duration = Duration::from_millis(500);
/// How many times attaching wakes an agent that went back to sleep before the pane was on it.
const ATTACH_TRIES: usize = 3;
/// The longest a `recv` waits.
const RECV_MAX_MS: u64 = 3600 * 1000;

fn send(stream: &mut UnixStream, r: &Response) -> io::Result<()> {
    stream.write_all(&response_line(r)?)
}

/// `r` as the line it goes over the socket as.
fn response_line(r: &Response) -> io::Result<Vec<u8>> {
    let mut line = serde_json::to_string(r).map_err(io::Error::other)?;
    line.push('\n');
    Ok(line.into_bytes())
}

pub(super) fn serve(state: &Arc<State>, stream: UnixStream) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let mut stream = stream;
    let request: Request = match serde_json::from_str(line.trim()) {
        Ok(r) => r,
        Err(e) => return send(&mut stream, &Response::error(format!("{}: {e}", proto::BAD_REQUEST))),
    };
    match request {
        Request::Watch => watch(state, &mut stream),
        Request::Attach { id, cols, rows } => attach(state, &mut stream, &mut reader, id, cols, rows),
        other => send(&mut stream, &answer(state, other)),
    }
}

/// The answer to a one-shot request.
fn answer(state: &Arc<State>, request: Request) -> Response {
    let starts = matches!(request, Request::Launch { .. } | Request::Spawn { .. });
    if starts && state.retiring() {
        return Response::error(proto::RESTARTING);
    }
    if let Some(word) = unknown_word(&request) {
        return Response::error(format!("{}: unknown {word}", proto::BAD_REQUEST));
    }
    match request {
        Request::Version => Response::ok().with_text(own_version()),
        Request::Launch { mut argv, kind, name, cwd, cols, rows, env, parent } => {
            let id = new_id(state);
            if let Err(e) = crate::context::wire(&mut argv, env.as_deref(), false) {
                crate::daemon::log(&format!("adding symdex for {id}: {e}"));
            }
            let spec = Spec {
                argv,
                kind,
                name,
                cwd: cwd.as_deref().map(paths::expand_home).unwrap_or_else(|| paths::expand_home("~")),
                cols: cols.unwrap_or(120),
                rows: rows.unwrap_or(40),
                env,
                parent: parent.and_then(|p| state.get(&p)).map(|p| p.id.clone()),
                role: None,
                cli_home: None,
            };
            match launch(state, id.clone(), spec) {
                Ok(()) => Response::ok().with_id(id),
                Err(e) => Response::error(format!("couldn't start it: {e}")),
            }
        }
        Request::Spawn { name, kind, argv, cwd, env, parent, role, task } => {
            match spawn(state, Hire { name, kind, argv, cwd, env, parent, role, task }) {
                Ok(id) => Response::ok().with_id(id),
                Err(e) => Response::error(e),
            }
        }
        Request::Send { from, to, kind, payload, force } => match post(state, Draft { from, to, kind, payload }, force) {
            Ok((ids, notes)) => {
                let r = Response::ok().with_id(ids.join(","));
                if notes.is_empty() { r } else { r.with_text(notes.join("\n")) }
            }
            Err(e) => Response::error(e),
        },
        Request::Recv { me, from, reply_to, kind, timeout_ms, max: _ } => {
            let me = me.filter(|m| state.get(m).is_some()).unwrap_or_else(|| USER.into());
            // Exited agents count: one that ended without reporting still sends its `done`.
            // One forgotten since is matched on the id given.
            let from = from.map(|f| broker::lookup(&state.peers(), Some(&me), &f).unwrap_or(f));
            let filter = Filter { from, reply_to, kind };
            let timeout = Duration::from_millis(timeout_ms.unwrap_or(proto::RECV_DEFAULT_MS).min(RECV_MAX_MS));
            match state.broker().take(&me, &filter, timeout) {
                Some(m) => Response::ok().with_messages(vec![m]),
                None => Response::error(proto::TIMED_OUT),
            }
        }
        Request::Read { id, lines } => match broker::lookup(&state.peers(), None, &id).and_then(|i| state.get(&i)) {
            Some(a) => Response::ok().with_id(a.id.clone()).with_text(a.text(lines.unwrap_or(60))),
            None => Response::error(format!("no session {id}")),
        },
        Request::List => Response::sessions(state.sessions()),
        Request::Kill { id } => match state.get(&id) {
            Some(a) if a.exited() => {
                state.remove(&id);
                Response::ok()
            }
            Some(a) => {
                a.kill();
                Response::ok()
            }
            None => Response::error(format!("no session {id}")),
        },
        Request::Forget { id } => match state.get(&id) {
            Some(a) if a.exited() => {
                state.remove(&id);
                Response::ok()
            }
            Some(_) => Response::error("it's still running: kill it first"),
            None => Response::error(format!("no session {id}")),
        },
        // `serve` streams these itself; they never get here.
        Request::Watch => Response::error(format!("{}: watch is a stream", proto::BAD_REQUEST)),
        Request::Attach { .. } => Response::error(format!("{}: attach is a stream", proto::BAD_REQUEST)),
    }
}

/// What in `request` is a word this daemon doesn't know: a message kind or verdict a newer
/// client added (read as `Unknown`). Such a request is a bad request, as it was before
/// `Unknown` existed, so the newer client hears it isn't understood rather than having its
/// message delivered as `unknown`.
fn unknown_word(request: &Request) -> Option<&'static str> {
    match request {
        Request::Send { kind: MessageKind::Unknown, .. } | Request::Recv { kind: Some(MessageKind::Unknown), .. } => Some("message kind"),
        Request::Send { payload: Payload { verdict: Some(Verdict::Unknown), .. }, .. } => Some("verdict"),
        _ => None,
    }
}

/// Make the connection agent `id`'s terminal, `cols` by `rows`, until the pane hangs up.
fn attach(state: &Arc<State>, stream: &mut UnixStream, reader: &mut BufReader<UnixStream>, id: String, cols: u16, rows: u16) -> io::Result<()> {
    let Some(agent) = state.get(&id) else {
        return send(stream, &Response::error(format!("no session {id}")));
    };
    if agent.exited() {
        return send(stream, &Response::error("it has exited"));
    }
    let token = state.next_token();
    let tx = crate::daemon::pty::spawn_writer(stream.try_clone()?);
    // Asleep: wake it first (its screen says so until its program draws). It can go
    // back to sleep before the pane is on it (nothing was attached): wake it again.
    // The reply goes out through the writer, as the agent takes the pane over.
    let mut tries = 0;
    loop {
        if let Err(e) = agent.wake() {
            let _ = tx.send(agent::Out::Bytes(response_line(&Response::error(format!("couldn't wake it: {e}")))?));
            return Ok(());
        }
        if agent.attach(&tx, response_line(&Response::ok())?, token, cols, rows).is_some() {
            break;
        }
        tries += 1;
        if agent.exited() || tries >= ATTACH_TRIES {
            let _ = tx.send(agent::Out::Bytes(response_line(&Response::error("it has exited"))?));
            return Ok(());
        }
    }
    drop(tx);
    // Read through the buffer: a client may send keys right behind its request.
    let result = pump(&agent, token, reader);
    agent.detach(token);
    result
}

/// Frames from an attached pane, until it hangs up.
fn pump(agent: &Agent, token: u64, stream: &mut impl Read) -> io::Result<()> {
    let mut head = [0u8; 5];
    let mut payload = Vec::new();
    loop {
        if stream.read_exact(&mut head).is_err() {
            return Ok(());
        }
        let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        if len > proto::FRAME_MAX {
            return Err(io::Error::other("frame too large"));
        }
        payload.resize(len, 0);
        stream.read_exact(&mut payload)?;
        match head[0] {
            proto::FRAME_INPUT => agent.input(token, &payload),
            proto::FRAME_RESIZE if len == 4 => {
                let cols = u16::from_be_bytes([payload[0], payload[1]]);
                let rows = u16::from_be_bytes([payload[2], payload[3]]);
                agent.resize(token, cols, rows);
            }
            _ => {}
        }
    }
}

/// Send the session list now, again whenever it changes, and every heartbeat regardless.
/// Watchers share one list per tick.
fn watch(state: &State, stream: &mut UnixStream) -> io::Result<()> {
    let mut last: Arc<str> = Arc::from("");
    let mut sent = Instant::now();
    loop {
        let line = state.sessions_line(WATCH_TICK / 2)?;
        if *line != *last || sent.elapsed() >= Duration::from_secs(proto::HEARTBEAT_SECS) {
            stream.write_all(line.as_bytes())?;
            stream.write_all(b"\n")?;
            last = line;
            sent = Instant::now();
        }
        std::thread::sleep(WATCH_TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::daemon::testing::{WAIT, kill_all, start, start_kind, state, wait_for};
    use nex_host::proto::Failure;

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
    fn recv_with_nothing_times_out() {
        let r = answer(&state(), recv("nobody"));
        assert_eq!(r.error, Some(proto::TIMED_OUT.into()));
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
}
