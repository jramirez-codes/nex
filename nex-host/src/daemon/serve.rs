//! One connection. `serve` reads its request line and sends back what `answer` gives for a
//! one-shot request, or runs the stream that `watch` or `attach` turns the connection into.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nex_host::notes::{self, Author, Saved};
use nex_host::paths::{self, expand_home};
use nex_host::proto::{self, MessageKind, NoteFolder, Payload, Request, Response, USER, Verdict, note_failure};
use nex_host::util::now_ms;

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
        other => {
            let recv = matches!(other, Request::Recv { .. });
            let r = answer(state, other);
            let sent = send(&mut stream, &r);
            // A client gone while its `recv` waited (a pipeline ended) never got what it took:
            // the batch goes back to the front of its mailbox for the next `recv`.
            if sent.is_err()
                && recv
                && let Some(batch) = r.messages
            {
                state.broker().put_back(batch);
            }
            sent
        }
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
            if let Err(e) = crate::agent_setup::symdex::wire(&mut argv, env.as_deref(), false) {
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
        Request::Recv { me, from, reply_to, kind, timeout_ms, max } => {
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
        Request::NoteList { dirs } => note_list(dirs),
        Request::NoteRead { dir, file } => note_read(&dir, &file),
        Request::NoteMake { dir, title, text, key } => note_make(&dir, title.as_deref(), &text, key.as_deref()),
        Request::NoteSave { dir, file, base, text } => note_save(&dir, &file, &base, &text),
        Request::NoteDelete { dir, file, identity } => note_delete(&dir, &file, identity.as_ref()),
        // `serve` streams these itself; they never get here.
        Request::Watch => Response::error(format!("{}: watch is a stream", proto::BAD_REQUEST)),
        Request::Attach { .. } => Response::error(format!("{}: attach is a stream", proto::BAD_REQUEST)),
    }
}

/// Each folder's notes, in the order asked; one that can't be listed says why.
fn note_list(dirs: Vec<String>) -> Response {
    let folders = dirs
        .into_iter()
        .map(|dir| match notes::list(&expand_home(&dir)) {
            Ok(notes) => NoteFolder { dir, notes, error: None },
            Err(e) => NoteFolder { dir, notes: Vec::new(), error: Some(e.to_string()) },
        })
        .collect();
    Response { ok: true, folders: Some(folders), ..Response::default() }
}

/// Note `file`'s text and metadata.
fn note_read(dir: &str, file: &str) -> Response {
    let dir = expand_home(dir);
    let found = notes::read(&dir, file).and_then(|text| Ok((text, notes::find(&dir, file)?)));
    match found {
        Ok((text, note)) => Response { ok: true, text: Some(text), note, ..Response::default() },
        Err(e) => note_failure(&e),
    }
}

/// A new note by you: titled (`text` is the body), or `text` as the whole note. Answered
/// with the note and the text its file holds (`text` itself when that can't be read back).
fn note_make(dir: &str, title: Option<&str>, text: &str, key: Option<&str>) -> Response {
    let dir = expand_home(dir);
    let made = match title {
        Some(title) => notes::create_keyed(&dir, title, text, &Author::You, now_ms(), key),
        None => notes::remake_keyed(&dir, text, &Author::You, now_ms(), key),
    };
    match made {
        Ok(note) => {
            let disk = notes::read(&dir, &note.file).unwrap_or_else(|_| text.to_string());
            Response { ok: true, text: Some(disk), note: Some(note), ..Response::default() }
        }
        Err(e) => note_failure(&e),
    }
}

/// Remove note `file` of folder `dir`; with `identity`, only that note, answering with the
/// file it was in.
fn note_delete(dir: &str, file: &str, identity: Option<&notes::Identity>) -> Response {
    let dir = expand_home(dir);
    let deleted = match identity {
        None => notes::delete(&dir, file).map(|()| file.to_string()),
        Some(identity) => notes::delete_if(&dir, file, identity),
    };
    match deleted {
        Ok(name) => Response { text: Some(name), ..Response::ok() },
        Err(e) => note_failure(&e),
    }
}

/// `text` over note `file`, only while it still holds `base`.
fn note_save(dir: &str, file: &str, base: &str, text: &str) -> Response {
    match notes::save_over(&expand_home(dir), file, base, text, &Author::You, now_ms()) {
        Ok(Saved::Written(note)) => Response { ok: true, note: Some(note), ..Response::default() },
        Ok(Saved::Changed { text, note }) => Response { ok: true, changed: true, text: Some(text), note: Some(note), ..Response::default() },
        Err(e) => note_failure(&e),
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

    /// A folder to keep notes in, removed (with what's in it) when dropped.
    struct Scratch(std::path::PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("nex-host-serve-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn dir(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn make(dir: &str, title: Option<&str>, text: &str) -> Request {
        Request::NoteMake { dir: dir.into(), title: title.map(String::from), text: text.into(), key: None }
    }

    fn read(dir: &str, file: &str) -> Request {
        Request::NoteRead { dir: dir.into(), file: file.into() }
    }

    fn save(dir: &str, file: &str, base: &str, text: &str) -> Request {
        Request::NoteSave { dir: dir.into(), file: file.into(), base: base.into(), text: text.into() }
    }

    #[test]
    fn notes_are_made_listed_read_and_saved() {
        let state = state();
        let folder = Scratch::new("round-trip");
        let (dir, missing) = (folder.dir(), format!("{}/nowhere", folder.dir()));

        let made = answer(&state, make(&dir, Some("Plan"), "- [ ] one\n"));
        assert!(made.ok, "{made:?}");
        let note = made.note.unwrap();
        assert_eq!((note.file.as_str(), note.title.as_str(), note.started_by.clone()), ("plan.md", "Plan", Some(Author::You)));
        assert_eq!(made.text.as_deref(), Some("# Plan\n\n- [ ] one\n"));

        let listed = answer(&state, Request::NoteList { dirs: vec![dir.clone(), missing.clone()] });
        let folders = listed.folders.unwrap();
        assert_eq!(folders.iter().map(|f| f.dir.as_str()).collect::<Vec<_>>(), [dir.as_str(), missing.as_str()]);
        assert_eq!((folders[0].notes.clone(), folders[0].error.clone()), (vec![note.clone()], None));
        assert_eq!((folders[1].notes.len(), folders[1].error.clone()), (0, None), "no notes folder: no notes, no error");

        let read_back = answer(&state, read(&dir, "plan.md"));
        assert!(read_back.ok);
        assert_eq!((read_back.text.as_deref(), read_back.note.as_ref()), (made.text.as_deref(), Some(&note)));
        let base = read_back.text.unwrap();

        let renamed = answer(&state, save(&dir, "plan.md", &base, "# Roadmap\n\n- [x] one\n"));
        assert!(renamed.ok && !renamed.changed && renamed.text.is_none(), "{renamed:?}");
        let moved = renamed.note.unwrap();
        assert_eq!((moved.file.as_str(), moved.title.as_str(), (moved.checked, moved.boxes)), ("roadmap.md", "Roadmap", (1, 1)));
        assert_eq!(moved.edited_by, Some(Author::You));

        // `base` is what the file held before that save: someone else changed it since.
        let stale = answer(&state, save(&dir, "roadmap.md", &base, "# Mine\n"));
        assert!(stale.ok && stale.changed, "{stale:?}");
        assert_eq!(stale.text.as_deref(), Some("# Roadmap\n\n- [x] one\n"));
        assert_eq!(stale.note.unwrap().file, "roadmap.md");
        let still = answer(&state, read(&dir, "roadmap.md"));
        assert_eq!(still.text.as_deref(), Some("# Roadmap\n\n- [x] one\n"), "the stale save wrote nothing");
    }

    #[test]
    fn a_note_is_deleted() {
        let state = state();
        let folder = Scratch::new("delete");
        let dir = folder.dir();
        let made = answer(&state, make(&dir, Some("Plan"), ""));
        assert!(made.ok, "{made:?}");
        let delete = || Request::NoteDelete { dir: dir.clone(), file: "plan.md".into(), identity: None };
        let note = made.note.expect("made");
        let other = notes::Identity { started_at: note.started_at + 1, started_by: note.started_by.clone() };
        let refused = answer(&state, Request::NoteDelete { dir: dir.clone(), file: "plan.md".into(), identity: Some(other) });
        assert!(refused.error.as_deref().is_some_and(|e| e.starts_with(nex_host::proto::NO_SUCH_NOTE)), "{refused:?}");

        let deleted = answer(&state, delete());
        assert!(deleted.ok, "{deleted:?}");
        let listed = answer(&state, Request::NoteList { dirs: vec![dir.clone()] }).folders.unwrap();
        assert!(listed[0].notes.is_empty());

        let again = answer(&state, delete());
        assert!(!again.ok);
        assert!(again.error.as_deref().is_some_and(|e| e.starts_with(nex_host::proto::NO_SUCH_NOTE)), "{again:?}");
    }

    #[test]
    fn a_missing_note_is_no_such_note() {
        let state = state();
        let folder = Scratch::new("missing");
        let dir = folder.dir();
        answer(&state, make(&dir, Some("Plan"), "x"));
        for request in [read(&dir, "gone.md"), save(&dir, "gone.md", "a", "b")] {
            let r = answer(&state, request);
            assert!(!r.ok);
            assert!(r.error.as_deref().is_some_and(|e| e.starts_with(proto::NO_SUCH_NOTE)), "{r:?}");
            assert_eq!(proto::note_error(r.error.as_deref().unwrap()).kind(), io::ErrorKind::NotFound);
        }
    }

    #[test]
    fn a_folder_that_cant_be_listed_says_why() {
        let state = state();
        let folder = Scratch::new("unlistable");
        // A file where the notes folder should be.
        std::fs::create_dir_all(folder.0.join(".nex")).unwrap();
        std::fs::write(folder.0.join(".nex/notes"), "not a folder").unwrap();
        let ok = Scratch::new("listable");
        let listed = answer(&state, Request::NoteList { dirs: vec![folder.dir(), ok.dir()] }).folders.unwrap();
        assert!(listed[0].notes.is_empty() && listed[0].error.is_some(), "{listed:?}");
        assert_eq!((listed[1].notes.len(), listed[1].error.clone()), (0, None), "the others are still answered");
    }

    #[test]
    fn a_make_with_the_same_key_twice_answers_the_same_file() {
        let state = state();
        let folder = Scratch::new("keyed");
        let dir = folder.dir();
        let keyed = |title: Option<&str>, text: &str, key: &str| Request::NoteMake {
            dir: dir.clone(),
            title: title.map(String::from),
            text: text.into(),
            key: Some(key.into()),
        };
        let one = answer(&state, keyed(Some("Untitled"), "", "k1")).note.unwrap();
        let again = answer(&state, keyed(Some("Untitled"), "", "k1")).note.unwrap();
        assert_eq!(one.file, again.file);
        let other = answer(&state, keyed(Some("Untitled"), "", "k2")).note.unwrap();
        assert_ne!(one.file, other.file);
        let whole = answer(&state, keyed(None, "# Kept\n", "k3")).note.unwrap();
        assert_eq!(whole.file, answer(&state, keyed(None, "# Kept\n", "k3")).note.unwrap().file);
    }

    #[test]
    fn a_note_made_without_a_title_keeps_its_text() {
        let state = state();
        let folder = Scratch::new("untitled");
        let dir = folder.dir();
        let text = "intro\n\n# Found Later\n\n- [ ] a\r\n";
        let made = answer(&state, make(&dir, None, text));
        assert!(made.ok, "{made:?}");
        let note = made.note.unwrap();
        assert_eq!((note.file.as_str(), note.title.as_str()), ("found-later.md", "Found Later"));
        assert_eq!(made.text.as_deref(), Some(text));
        assert_eq!(answer(&state, read(&dir, &note.file)).text.as_deref(), Some(text));
    }
}
