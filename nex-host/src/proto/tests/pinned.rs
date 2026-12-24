//! Today's lines, byte for byte: the value behind each line of the fixture files.

use crate::notes::Note;
use crate::proto::*;

use super::{fixtures, full_note, full_session, payload, session, value};

/// The value behind each request fixture, in both protocols.
pub(super) fn requests() -> Vec<(&'static str, Request)> {
    [session_requests(), message_requests(), note_requests()].concat()
}

/// Starting, watching, reading and ending sessions, and the version.
fn session_requests() -> Vec<(&'static str, Request)> {
    let env = || Some(vec![("PATH".to_string(), "/usr/bin".to_string())]);
    let launch = Request::Launch { argv: vec![], kind: None, name: None, cwd: None, cols: None, rows: None, env: None, parent: None };
    let launch_full = Request::Launch {
        argv: vec!["claude".into(), "--continue".into()],
        kind: Some("claude".into()),
        name: Some("nex".into()),
        cwd: Some("~/code/nex".into()),
        cols: Some(120),
        rows: Some(40),
        env: env(),
        parent: Some("a1b2c3d4".into()),
    };
    let id = || "a1b2c3d4".to_string();
    vec![
        ("request launch minimal", launch),
        ("request launch full", launch_full),
        ("request list", Request::List),
        ("request watch", Request::Watch),
        ("request kill", Request::Kill { id: id() }),
        ("request forget", Request::Forget { id: id() }),
        ("request attach", Request::Attach { id: id(), cols: 80, rows: 24 }),
        ("request read minimal", Request::Read { id: id(), lines: None }),
        ("request read full", Request::Read { id: id(), lines: Some(100) }),
        ("request version", Request::Version),
    ]
}

/// Spawning a helper, and sending and receiving messages.
fn message_requests() -> Vec<(&'static str, Request)> {
    let env = || Some(vec![("PATH".to_string(), "/usr/bin".to_string())]);
    let spawn =
        Request::Spawn { name: "reviewer".into(), kind: None, argv: vec![], cwd: None, env: None, parent: None, role: None, task: "Review".into() };
    let spawn_full = Request::Spawn {
        name: "reviewer".into(),
        kind: Some("codex".into()),
        argv: vec!["codex".into(), "--full-auto".into()],
        cwd: Some("/home/u/code/nex".into()),
        env: env(),
        parent: Some("a1b2c3d4".into()),
        role: Some("review".into()),
        task: "Review".into(),
    };
    let send = Request::Send { from: None, to: "lead".into(), kind: MessageKind::Note, payload: Payload::text("hi"), force: false };
    let send_full = Request::Send { from: Some("a1b2c3d4".into()), to: "@task".into(), kind: MessageKind::Done, payload: payload(), force: true };
    let recv = Request::Recv { me: None, from: None, reply_to: None, kind: None, timeout_ms: None, max: None };
    let recv_full = Request::Recv {
        me: Some("a1b2c3d4".into()),
        from: Some("reviewer".into()),
        reply_to: Some("m9".into()),
        kind: Some(MessageKind::Reply),
        timeout_ms: Some(5_000),
        max: None,
    };
    let recv_batch =
        Request::Recv { me: Some("a1b2c3d4".into()), from: None, reply_to: None, kind: None, timeout_ms: Some(30_000), max: Some(RECV_BATCH_MAX) };
    vec![
        ("request spawn minimal", spawn),
        ("request spawn full", spawn_full),
        ("request send minimal", send),
        ("request send full", send_full),
        ("request recv minimal", recv),
        ("request recv full", recv_full),
        ("request recv batch", recv_batch),
    ]
}

/// Listing, reading and changing project notes.
fn note_requests() -> Vec<(&'static str, Request)> {
    vec![
        ("request note list", Request::NoteList { dirs: vec!["/home/user/project".into(), "~/work/demo".into()] }),
        ("request note read", Request::NoteRead { dir: "/home/user/project".into(), file: "plan.md".into() }),
        ("request note make minimal", Request::NoteMake { dir: "/home/user/project".into(), title: None, text: "# Plan\n".into(), key: None }),
        (
            "request note make full",
            Request::NoteMake { dir: "~/work/demo".into(), title: Some("Plan".into()), text: "- [ ] one\n".into(), key: Some("k-1".into()) },
        ),
        (
            "request note save",
            Request::NoteSave {
                dir: "/home/user/project".into(),
                file: "plan.md".into(),
                base: "# Plan\n".into(),
                text: "# Plan\n\n- [x] one\n".into(),
            },
        ),
        ("request note seen", Request::NoteSeen { dir: "/home/user/project".into(), ids: vec![1783012130078720000] }),
        ("request note delete", Request::NoteDelete { dir: "/home/user/project".into(), file: "plan.md".into(), identity: None }),
        (
            "request note delete identity",
            Request::NoteDelete {
                dir: "/home/user/project".into(),
                file: "plan.md".into(),
                identity: Some(crate::notes::Identity { started_at: 1700000000000, started_by: Some(crate::notes::Author::You) }),
            },
        ),
        (
            "request note move",
            Request::NoteMove {
                dir: "/home/user/project".into(),
                file: "plan.md".into(),
                folder: "plans/q1".into(),
                identity: crate::notes::Identity { started_at: 1700000000000, started_by: Some(crate::notes::Author::You) },
            },
        ),
    ]
}

/// The value behind each response fixture of the current protocol.
pub(super) fn responses() -> Vec<(&'static str, Response)> {
    let msg = Message {
        id: "m12".into(),
        from: "b7c1d2e3".into(),
        from_name: "reviewer".into(),
        to: "a1b2c3d4".into(),
        to_name: "lead".into(),
        kind: MessageKind::Done,
        payload: payload(),
        re: Some("Review the diff".into()),
        more: Some("~/.nex/run/mail/m12.md".into()),
        more_lines: Some(340),
        sent: 3_000,
    };
    let second = Message {
        id: "m13".into(),
        from: "b7c1d2e3".into(),
        from_name: "reviewer".into(),
        to: "a1b2c3d4".into(),
        to_name: "lead".into(),
        kind: MessageKind::Note,
        payload: Payload::text("one more"),
        re: None,
        more: None,
        more_lines: None,
        sent: 3_100,
    };
    // Not `Response::sessions`, which reads `$HOME`.
    let listed = |s: Session| Response { ok: true, sessions: Some(vec![s]), home: Some("/home/u".into()), ..Response::default() };
    vec![
        ("response ok", Response::ok()),
        ("response error", Response::error("no session x")),
        ("response started", Response::ok().with_id("a1b2c3d4")),
        ("response sent with a note", Response::ok().with_id("m1,m2").with_text("note")),
        ("response received", Response::ok().with_messages(vec![msg.clone()])),
        ("response received a batch", Response::ok().with_messages(vec![msg, second])),
        ("response screen", Response::ok().with_id("a1b2c3d4").with_text("$ cargo test\nok")),
        ("response version", Response::ok().with_text("nex-host 0.20.0 (protocol 8)")),
        ("response sessions full", listed(full_session())),
        ("response sessions minimal", listed(session())),
        ("response sessions sleeping", listed(Session { status: Status::Sleeping, ..session() })),
        ("response sessions from an older daemon", Response { daemon_version: Some("older".into()), ..listed(session()) }),
        (
            "response sessions with mail",
            Response {
                mail: vec![
                    Sent { id: "m14".into(), from: "a1b2c3d4".into(), to: "b7c1d2e3".into(), kind: MessageKind::Task, verdict: None, sent: 3_200 },
                    Sent {
                        id: "m15".into(),
                        from: "b7c1d2e3".into(),
                        to: "a1b2c3d4".into(),
                        kind: MessageKind::Done,
                        verdict: Some(Verdict::Changes),
                        sent: 3_300,
                    },
                ],
                ..listed(session())
            },
        ),
        ("response bad request", Response::error(format!("{BAD_REQUEST}: unknown variant `x`"))),
        ("response timed out", Response::error(TIMED_OUT)),
        ("response restarting", Response::error(RESTARTING)),
        (
            "response note list",
            Response {
                ok: true,
                folders: Some(vec![
                    NoteFolder { dir: "/home/user/project".into(), notes: vec![full_note()], error: None },
                    NoteFolder { dir: "~/work/demo".into(), notes: vec![], error: Some("Permission denied (os error 13)".into()) },
                ]),
                ..Response::default()
            },
        ),
        ("response note", Response { ok: true, text: Some("# Plan\n".into()), note: Some(full_note()), ..Response::default() }),
        (
            "response note fresh",
            Response {
                ok: true,
                text: Some("# Plan\n\n- [x] one\n".into()),
                note: Some(Note {
                    fresh: vec![crate::notes::FreshLine { line: 2, hash: crate::notes::line_hash("- [x] one"), id: 1783012130078720000 }],
                    ..full_note()
                }),
                ..Response::default()
            },
        ),
        (
            "response note changed",
            Response { ok: true, changed: true, text: Some("# Plan\n\n- [x] one\n".into()), note: Some(full_note()), ..Response::default() },
        ),
        ("response no such note", Response::error(format!("{NO_SUCH_NOTE}: plan.md"))),
    ]
}

/// Every fixture line is today's value of its name, byte for byte and parsed back, and every
/// value has a line.
fn pinned(fixtures: &[(String, String)], requests: &[(&'static str, Request)], responses: &[(&'static str, Response)]) {
    for (name, line) in fixtures {
        if name.starts_with("request ") {
            let want = value(requests, name);
            assert_eq!(serde_json::to_string(want).unwrap(), *line, "{name}");
            assert_eq!(serde_json::from_str::<Request>(line).unwrap(), *want, "{name}");
        } else {
            let want = value(responses, name);
            assert_eq!(serde_json::to_string(want).unwrap(), *line, "{name}");
            assert_eq!(serde_json::from_str::<Response>(line).unwrap(), *want, "{name}");
        }
    }
    for name in requests.iter().map(|(n, _)| n).chain(responses.iter().map(|(n, _)| n)) {
        assert!(fixtures.iter().any(|(n, _)| n == name), "no line for {name}");
    }
}

/// Requests and responses, each under its fixture's name.
type Named = (Vec<(&'static str, Request)>, Vec<(&'static str, Response)>);

/// Protocol 7 as it was: today's values but for its version line, without the move.
fn protocol_7() -> Named {
    let (mut requests, mut responses) = (requests(), responses());
    requests.retain(|(n, _)| *n != "request note move");
    version(&mut responses, 7);
    (requests, responses)
}

/// Protocol 6 as it was: protocol 7 without the fresh lines.
fn protocol_6() -> Named {
    let (mut requests, mut responses) = protocol_7();
    requests.retain(|(n, _)| *n != "request note seen");
    responses.retain(|(n, _)| *n != "response note fresh");
    version(&mut responses, 6);
    (requests, responses)
}

/// Make the version line among `responses` the one `protocol` sent.
fn version(responses: &mut [(&'static str, Response)], protocol: u32) {
    for (name, response) in responses {
        if *name == "response version" {
            *response = Response::ok().with_text(format!("nex-host 0.20.0 (protocol {protocol})"));
        }
    }
}

#[test]
fn protocol_5_lines_are_pinned() {
    // Protocol 5 as it was: protocol 6 without the delete or the mail.
    let (mut requests, mut responses) = protocol_6();
    requests.retain(|(n, _)| !n.starts_with("request note delete"));
    responses.retain(|(n, _)| *n != "response sessions with mail");
    version(&mut responses, 5);
    let fixtures = fixtures(include_str!("../fixtures/protocol-5.jsonl"));
    pinned(&fixtures, &requests, &responses);
}

#[test]
fn protocol_6_lines_are_pinned() {
    let (requests, responses) = protocol_6();
    let fixtures = fixtures(include_str!("../fixtures/protocol-6.jsonl"));
    pinned(&fixtures, &requests, &responses);
}

#[test]
fn protocol_7_lines_are_pinned() {
    let (requests, responses) = protocol_7();
    let fixtures = fixtures(include_str!("../fixtures/protocol-7.jsonl"));
    pinned(&fixtures, &requests, &responses);
}

#[test]
fn protocol_8_lines_are_pinned() {
    assert_eq!(PROTOCOL, 8);
    let fixtures = fixtures(include_str!("../fixtures/protocol-8.jsonl"));
    pinned(&fixtures, &requests(), &responses());
}
