use std::io::ErrorKind;

use crate::notes::{Author, Note};

use crate::proto::session::TITLE_EVENT_MAX;
use crate::proto::*;
fn session() -> Session {
    Session {
        id: "a1b2c3d4".into(),
        kind: "claude".into(),
        name: "nex".into(),
        cwd: "/home/u/code/nex".into(),
        argv: vec!["claude".into()],
        pid: 42,
        started: 1_000,
        title: None,
        bell: false,
        attached: false,
        last_output: 0,
        last_input: 0,
        exit: None,
        claude: None,
        running: None,
        status: Status::Idle,
        parent: None,
        role: None,
        last_message: 0,
        subagents: Vec::new(),
    }
}

#[test]
fn protocol_2_sessions_still_parse() {
    let old = r#"{"id":"a","kind":"claude","name":"n","cwd":"/","argv":[],"pid":1,"started":0,"last_output":0,"last_input":0,"status":"idle"}"#;
    let s: Session = serde_json::from_str(old).unwrap();
    assert_eq!((s.parent, s.role, s.last_message), (None, None, 0));
    assert!(s.subagents.is_empty());
}

#[test]
fn message_requests_are_tagged_json() {
    let r: Request = serde_json::from_str(r#"{"op":"send","to":"@parent","kind":"done","body":"ok","verdict":"approved"}"#).unwrap();
    assert!(matches!(r, Request::Send { kind: MessageKind::Done, payload: Payload { verdict: Some(Verdict::Approved), .. }, force: false, .. }));
    let r: Request = serde_json::from_str(r#"{"op":"recv","from":"build","timeout_ms":5}"#).unwrap();
    assert!(matches!(r, Request::Recv { me: None, timeout_ms: Some(5), .. }));
    let r: Request = serde_json::from_str(r#"{"op":"recv","max":64}"#).unwrap();
    assert!(matches!(r, Request::Recv { max: Some(64), .. }));
    assert_eq!(MessageKind::parse("ask"), Some(MessageKind::Ask));
    assert_eq!(Verdict::parse("changes"), Some(Verdict::Changes));
}

#[test]
fn payloads_sit_at_the_top_level() {
    let payload = Payload {
        body: "ok".into(),
        reply_to: Some("m9".into()),
        verdict: Some(Verdict::Changes),
        files: vec!["a.rs".into()],
        pr: Some("42".into()),
    };
    let send = Request::Send { from: Some("a1".into()), to: "@task".into(), kind: MessageKind::Done, payload: payload.clone(), force: true };
    let line = r#"{"op":"send","from":"a1","to":"@task","kind":"done","body":"ok","reply_to":"m9","verdict":"changes","files":["a.rs"],"pr":"42","force":true}"#;
    assert_eq!(serde_json::to_string(&send).unwrap(), line);
    assert_eq!(serde_json::from_str::<Request>(line).unwrap(), send);
    let bare = r#"{"op":"send","to":"lead","kind":"note","body":"hi"}"#;
    let r: Request = serde_json::from_str(bare).unwrap();
    assert_eq!(r, Request::Send { from: None, to: "lead".into(), kind: MessageKind::Note, payload: Payload::text("hi"), force: false });
    assert_eq!(serde_json::to_string(&r).unwrap(), r#"{"op":"send","to":"lead","kind":"note","body":"hi","force":false}"#);

    let m = Message {
        id: "m12".into(),
        from: "b7".into(),
        from_name: "reviewer".into(),
        to: "a1".into(),
        to_name: "lead".into(),
        kind: MessageKind::Done,
        payload,
        re: Some("Review it".into()),
        more: Some("~/.nex/run/mail/m12.md".into()),
        more_lines: Some(40),
        sent: 7,
    };
    let json = serde_json::to_value(&m).unwrap();
    let want = serde_json::json!({
        "id": "m12", "from": "b7", "from_name": "reviewer", "to": "a1", "to_name": "lead", "kind": "done",
        "body": "ok", "reply_to": "m9", "re": "Review it", "verdict": "changes", "files": ["a.rs"], "pr": "42",
        "more": "~/.nex/run/mail/m12.md", "more_lines": 40, "sent": 7,
    });
    assert_eq!(json, want);
    assert_eq!(serde_json::from_value::<Message>(want).unwrap(), m);
    let old = r#"{"id":"m1","from":"user","from_name":"user","to":"a","to_name":"a","kind":"note","body":"x","sent":0}"#;
    assert_eq!(serde_json::from_str::<Message>(old).unwrap().payload, Payload::text("x"));
}

#[test]
fn requests_are_tagged_json() {
    let r = Request::Attach { id: "x".into(), cols: 80, rows: 24 };
    let line = serde_json::to_string(&r).unwrap();
    assert_eq!(line, r#"{"op":"attach","id":"x","cols":80,"rows":24}"#);
    assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), r);
    assert_eq!(serde_json::from_str::<Request>(r#"{"op":"list"}"#).unwrap(), Request::List);
    let launch: Request = serde_json::from_str(r#"{"op":"launch","argv":["claude"]}"#).unwrap();
    assert!(matches!(launch, Request::Launch { cwd: None, .. }));
    let launch: Request = serde_json::from_str(r#"{"op":"launch","argv":[],"kind":"shell"}"#).unwrap();
    assert!(matches!(launch, Request::Launch { ref argv, .. } if argv.is_empty()));
    assert!(matches!(launch, Request::Launch { cwd: None, parent: None, .. }));
    let launch =
        Request::Launch { argv: vec!["x".into()], kind: None, name: None, cwd: None, cols: None, rows: None, env: None, parent: Some("a1".into()) };
    let line = serde_json::to_string(&launch).unwrap();
    assert!(line.contains(r#""parent":"a1""#), "{line}");
    assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), launch);
}

#[test]
fn a_pipelines_title_is_its_counts_then_its_last_event() {
    let t = pipeline_title("2 building · 1 in review", "\n✓ build (PR 7) approved:\tmerged\n");
    assert_eq!(t, "2 building · 1 in review — ✓ build (PR 7) approved: merged");
    assert_eq!(split_pipeline_title(&t), ("2 building · 1 in review", "✓ build (PR 7) approved: merged"));
    // Nothing said yet: the counts alone. An event that has a dash of its own splits once.
    assert_eq!(pipeline_title("1 building", "  "), "1 building");
    assert_eq!(split_pipeline_title("1 building"), ("1 building", ""));
    assert_eq!(split_pipeline_title("1 merged — ✓ done — really"), ("1 merged", "✓ done — really"));
    assert_eq!(split_pipeline_title(&pipeline_title("", "✗ stopped")), ("", "✗ stopped"));
    let long = pipeline_title("1 building", &"é".repeat(500));
    assert_eq!(split_pipeline_title(&long).1.chars().count(), TITLE_EVENT_MAX + 1, "cut, with an ellipsis");
    // The ellipsis is for what was cut: not for control characters left out, nor for
    // an event that just fits.
    assert_eq!(pipeline_title("1 building", "✓ \x1b[1mbuild\x07 \x1b done"), "1 building — ✓ [1mbuild done");
    let fits = "é".repeat(TITLE_EVENT_MAX);
    assert_eq!(split_pipeline_title(&pipeline_title("1 building", &fits)).1, fits);
    assert!(pipeline_title("1 building", &format!("{fits}\x07")).ends_with('é'));
    assert!(pipeline_title("1 building", &format!("\x07{fits}é")).ends_with("é…"));
}

#[test]
fn sessions_round_trip() {
    let mut s = session();
    s.claude = Some(Claude { status: Some("busy".into()), ..Claude::default() });
    let r = Response::sessions(vec![s]);
    let back: Response = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back, r);
}

#[test]
fn status_prefers_exit_then_claude_then_bell_then_title_then_output() {
    let mut s = session();
    s.exit = Some(0);
    s.bell = true;
    assert_eq!(s.compute_status(10_000), Status::Exited);

    let mut s = session();
    s.claude = Some(Claude { status: Some("waiting_for_permission".into()), ..Claude::default() });
    assert_eq!(s.compute_status(10_000), Status::NeedsYou);
    s.claude = Some(Claude { status: Some("busy".into()), ..Claude::default() });
    assert_eq!(s.compute_status(10_000), Status::Working);
    s.bell = true;
    assert_eq!(s.compute_status(10_000), Status::NeedsYou);

    let mut s = session();
    s.title = Some("✳ Fix the tests".into());
    assert_eq!(s.compute_status(10_000), Status::Idle);
    s.title = Some("✻ Fix the tests".into());
    assert_eq!(s.compute_status(10_000), Status::Working);
    s.title = Some("Fix the tests".into());
    s.last_output = 9_500;
    assert_eq!(s.compute_status(10_000), Status::Working);
    s.last_input = 9_400;
    assert_eq!(s.compute_status(10_000), Status::Idle, "just the echo of typing");
    s.last_input = 0;
    assert_eq!(s.compute_status(20_000), Status::Idle);
}

#[test]
fn versions_compare_by_number_then_protocol() {
    assert!(older("nex-host 0.12.2 (protocol 3)", "nex-host 0.12.10 (protocol 3)"));
    assert!(older("nex-host 0.12.2 (protocol 3)", "nex-host 0.13.0-rc1 (protocol 3)"));
    assert!(older("nex-host 0.12.2 (protocol 2)", "nex-host 0.12.2 (protocol 3)"));
    assert!(!older("nex-host 0.12.2 (protocol 3)", "nex-host 0.12.2 (protocol 3)"));
    assert!(!older("nex-host 0.13.0 (protocol 3)", "nex-host 0.12.2 (protocol 3)"), "never a newer one");
    assert!(!older("something else", &version_line()));
    assert!(!older(&version_line(), "garbage"));
    assert_eq!(serde_json::from_str::<Request>(r#"{"op":"version"}"#).unwrap(), Request::Version);
}

#[test]
fn frames_carry_their_length() {
    assert_eq!(frame(FRAME_INPUT, b"hi"), vec![0, 0, 0, 0, 2, b'h', b'i']);
    assert_eq!(resize_frame(120, 40), vec![1, 0, 0, 0, 4, 0, 120, 0, 40]);
}

#[test]
fn a_sleeping_session_reads_as_idle_to_clients_that_dont_know_sleeping() {
    // `Status` as clients before sleeping have it.
    #[derive(serde::Deserialize, Debug, PartialEq)]
    #[serde(rename_all = "snake_case")]
    enum OldStatus {
        NeedsYou,
        Working,
        Idle,
        Exited,
    }
    #[derive(serde::Deserialize)]
    struct OldSession {
        status: OldStatus,
        exit: Option<i32>,
    }
    let asleep = Session { status: Status::Sleeping, ..session() };
    let line = serde_json::to_string(&asleep).unwrap();
    let old: OldSession = serde_json::from_str(&line).unwrap();
    assert_eq!((old.status, old.exit), (OldStatus::Idle, None));
    assert_eq!(serde_json::from_str::<Session>(&line).unwrap(), asleep, "and this version reads it back");
    let awake = serde_json::to_string(&session()).unwrap();
    assert!(!awake.contains("sleeping"), "{awake}");
    assert_eq!(
        serde_json::from_str::<Response>(&format!(r#"{{"ok":true,"sessions":[{line}]}}"#)).unwrap().sessions.unwrap()[0].status,
        Status::Sleeping
    );
}

#[test]
fn a_status_this_version_doesnt_know_is_idle() {
    assert_eq!(serde_json::from_str::<Status>(r#""hibernating""#).unwrap(), Status::Idle);
    assert_eq!(serde_json::from_str::<Status>(r#""sleeping""#).unwrap(), Status::Sleeping);
    assert_eq!(serde_json::to_string(&Status::NeedsYou).unwrap(), r#""needs_you""#);
    assert_eq!(Status::Sleeping.label(), "sleeping");
}

/// A fixture file's lines, each with the name the `# ` line before it gives. A `# ` line
/// with no JSON after it is a note.
fn fixtures(text: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut name = None;
    for line in text.lines().filter(|l| !l.is_empty()) {
        if let Some(comment) = line.strip_prefix("# ") {
            name = Some(comment.to_string());
        } else {
            let name = name.take().unwrap_or_else(|| panic!("a fixture with no name: {line}"));
            assert!(found.iter().all(|(n, _)| *n != name), "two fixtures named {name}");
            found.push((name, line.to_string()));
        }
    }
    found
}

/// The value behind each request fixture, in both protocols.
fn requests() -> Vec<(&'static str, Request)> {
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
    let id = || "a1b2c3d4".to_string();
    vec![
        ("request launch minimal", launch),
        ("request launch full", launch_full),
        ("request list", Request::List),
        ("request watch", Request::Watch),
        ("request kill", Request::Kill { id: id() }),
        ("request forget", Request::Forget { id: id() }),
        ("request attach", Request::Attach { id: id(), cols: 80, rows: 24 }),
        ("request spawn minimal", spawn),
        ("request spawn full", spawn_full),
        ("request send minimal", send),
        ("request send full", send_full),
        ("request recv minimal", recv),
        ("request recv full", recv_full),
        ("request recv batch", recv_batch),
        ("request read minimal", Request::Read { id: id(), lines: None }),
        ("request read full", Request::Read { id: id(), lines: Some(100) }),
        ("request version", Request::Version),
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
        ("request note delete", Request::NoteDelete { dir: "/home/user/project".into(), file: "plan.md".into(), identity: None }),
        (
            "request note delete identity",
            Request::NoteDelete {
                dir: "/home/user/project".into(),
                file: "plan.md".into(),
                identity: Some(crate::notes::Identity { started_at: 1700000000000, started_by: Some(crate::notes::Author::You) }),
            },
        ),
    ]
}

/// A [`Payload`] with every field set.
fn payload() -> Payload {
    Payload {
        body: "Two issues.\nSee below.".into(),
        reply_to: Some("m9".into()),
        verdict: Some(Verdict::Changes),
        files: vec!["src/cli.rs".into()],
        pr: Some("42".into()),
    }
}

/// A [`Session`] with every field set.
fn full_session() -> Session {
    Session {
        title: Some("✳ Fix the tests".into()),
        bell: true,
        attached: true,
        last_output: 2_000,
        last_input: 1_500,
        exit: Some(0),
        claude: Some(Claude {
            session_id: Some("5f0c".into()),
            name: Some("fix-tests".into()),
            status: Some("idle".into()),
            cwd: Some("/home/u/code/nex".into()),
        }),
        running: Some("claude".into()),
        status: Status::Exited,
        parent: Some("e5f6a7b8".into()),
        role: Some("review".into()),
        last_message: 1_800,
        subagents: vec![SubAgent { id: "t1".into(), name: "Find the bug".into(), role: Some("Explore".into()), started: 1_200, done: true }],
        ..session()
    }
}

/// A [`Note`] with every field set.
fn full_note() -> Note {
    Note {
        file: "plan.md".into(),
        title: "Plan".into(),
        started_by: Some(Author::You),
        started_at: 4_000,
        edited_by: Some(Author::Agent { name: "builder".into(), cli: Some("claude".into()) }),
        edited_at: 5_000,
        checked: 1,
        boxes: 3,
    }
}

/// The value behind each response fixture of the current protocol.
fn responses() -> Vec<(&'static str, Response)> {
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
        ("response version", Response::ok().with_text("nex-host 0.20.0 (protocol 6)")),
        ("response sessions full", listed(full_session())),
        ("response sessions minimal", listed(session())),
        ("response sessions sleeping", listed(Session { status: Status::Sleeping, ..session() })),
        ("response sessions from an older daemon", Response { daemon_version: Some("older".into()), ..listed(session()) }),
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
            "response note changed",
            Response { ok: true, changed: true, text: Some("# Plan\n\n- [x] one\n".into()), note: Some(full_note()), ..Response::default() },
        ),
        ("response no such note", Response::error(format!("{NO_SUCH_NOTE}: plan.md"))),
    ]
}

/// The value `table` has for the fixture `name`.
fn value<'a, T>(table: &'a [(&str, T)], name: &str) -> &'a T {
    &table.iter().find(|(n, _)| *n == name).unwrap_or_else(|| panic!("no value for the fixture {name}")).1
}

#[test]
fn protocol_5_lines_are_pinned() {
    // Protocol 5 as it was: today's values but for its version line, without the delete.
    let mut requests = requests();
    requests.retain(|(n, _)| !n.starts_with("request note delete"));
    let mut responses = responses();
    for (name, response) in &mut responses {
        if *name == "response version" {
            *response = Response::ok().with_text("nex-host 0.20.0 (protocol 5)");
        }
    }
    let fixtures = fixtures(include_str!("../fixtures/protocol-5.jsonl"));
    pinned(&fixtures, &requests, &responses);
}

#[test]
fn protocol_6_lines_are_pinned() {
    assert_eq!(PROTOCOL, 6);
    let fixtures = fixtures(include_str!("../fixtures/protocol-6.jsonl"));
    pinned(&fixtures, &requests(), &responses());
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

#[test]
fn protocol_4_lines_still_parse() {
    // What protocol 4 said: today's values, but for its own version line, and without the
    // note requests, which it didn't have.
    let mut requests = requests();
    requests.retain(|(n, _)| !n.starts_with("request note "));
    let mut responses = responses();
    responses.retain(|(n, _)| !n.starts_with("response note") && *n != "response no such note");
    for (name, response) in &mut responses {
        if *name == "response version" {
            *response = Response::ok().with_text("nex-host 0.19.0 (protocol 4)");
        }
    }
    let fixtures = fixtures(include_str!("../fixtures/protocol-4.jsonl"));
    for (name, line) in &fixtures {
        if name.starts_with("request ") {
            let parsed: Request = serde_json::from_str(line).unwrap();
            assert_eq!(parsed, *value(&requests, name), "{name}");
            assert_eq!(serde_json::to_string(&parsed).unwrap(), *line, "{name}");
        } else {
            assert_eq!(serde_json::from_str::<Response>(line).unwrap(), *value(&responses, name), "{name}");
        }
    }
    for name in requests.iter().map(|(n, _)| n).chain(responses.iter().map(|(n, _)| n)) {
        assert!(fixtures.iter().any(|(n, _)| n == name), "no line for {name}");
    }
}

#[test]
fn protocol_3_lines_still_parse() {
    // What protocol 3 said: today's values, but for its own version line, and without
    // sleeping sessions or batches, which it didn't have.
    let mut requests = requests();
    requests.retain(|(n, _)| *n != "request recv batch" && !n.starts_with("request note "));
    let mut responses = responses();
    responses.retain(|(n, _)| {
        !["response sessions sleeping", "response received a batch", "response no such note"].contains(n) && !n.starts_with("response note")
    });
    for (name, response) in &mut responses {
        if *name == "response version" {
            *response = Response::ok().with_text("nex-host 0.16.0 (protocol 3)");
        }
    }
    let fixtures = fixtures(include_str!("../fixtures/protocol-3.jsonl"));
    for (name, line) in &fixtures {
        if name.starts_with("request ") {
            let parsed: Request = serde_json::from_str(line).unwrap();
            assert_eq!(parsed, *value(&requests, name), "{name}");
            assert_eq!(serde_json::to_string(&parsed).unwrap(), *line, "{name}");
        } else {
            assert_eq!(serde_json::from_str::<Response>(line).unwrap(), *value(&responses, name), "{name}");
        }
    }
    for name in requests.iter().map(|(n, _)| n).chain(responses.iter().map(|(n, _)| n)) {
        assert!(fixtures.iter().any(|(n, _)| n == name), "no line for {name}");
    }
}

#[test]
fn failures_read_from_their_text() {
    let restarting_later = format!("couldn't start it: {RESTARTING}");
    for (text, failure, kind) in [
        (format!("{BAD_REQUEST}: x"), Failure::BadRequest, ErrorKind::InvalidInput),
        (TIMED_OUT.to_string(), Failure::TimedOut, ErrorKind::TimedOut),
        (RESTARTING.to_string(), Failure::Restarting, ErrorKind::ResourceBusy),
        (restarting_later, Failure::Restarting, ErrorKind::ResourceBusy),
        ("no session x".to_string(), Failure::Other, ErrorKind::Other),
    ] {
        let r = Response::error(text.clone());
        assert_eq!(r.failure(), Some(failure), "{text}");
        let e = r.into_result().unwrap_err();
        assert_eq!((e.kind(), e.to_string()), (kind, text));
    }
    let silent = Response { ok: false, error: None, ..Response::default() };
    assert_eq!(silent.failure(), Some(Failure::Other));
    let e = silent.into_result().unwrap_err();
    assert_eq!((e.kind(), e.to_string()), (ErrorKind::Other, "failed".to_string()));
    assert_eq!(Response::ok().failure(), None);
    assert_eq!(Response::ok().into_result().unwrap(), Response::ok());
}

#[test]
fn unknown_kinds_and_verdicts_are_tolerated() {
    let line = r#"{"id":"m1","from":"a","from_name":"a","to":"b","to_name":"b","kind":"handoff","body":"x","verdict":"maybe","sent":0}"#;
    let m: Message = serde_json::from_str(line).unwrap();
    assert_eq!((m.kind, m.payload.verdict), (MessageKind::Unknown, Some(Verdict::Unknown)));
    let r: Request = serde_json::from_str(r#"{"op":"send","to":"b","kind":"handoff","body":"x","verdict":"maybe"}"#).unwrap();
    assert!(matches!(r, Request::Send { kind: MessageKind::Unknown, payload: Payload { verdict: Some(Verdict::Unknown), .. }, .. }));

    assert_eq!(MessageKind::parse("unknown"), None);
    assert_eq!(Verdict::parse("unknown"), None);
    assert!(!MessageKind::ALL.contains(&MessageKind::Unknown));
    assert!(!Verdict::ALL.contains(&Verdict::Unknown));
    for kind in MessageKind::ALL {
        assert_eq!(MessageKind::parse(kind.label()), Some(kind));
        assert_eq!(serde_json::from_value::<MessageKind>(kind.label().into()).unwrap(), kind);
    }
    for verdict in Verdict::ALL {
        assert_eq!(Verdict::parse(verdict.label()), Some(verdict));
        assert_eq!(serde_json::from_value::<Verdict>(verdict.label().into()).unwrap(), verdict);
    }
}

#[test]
fn builders_match_hand_built_responses() {
    assert_eq!(Response::ok().with_id("a"), Response { ok: true, id: Some("a".into()), ..Response::default() });
    assert_eq!(Response::ok().with_text("t"), Response { ok: true, text: Some("t".into()), ..Response::default() });
    assert_eq!(Response::ok().with_messages(vec![]), Response { ok: true, messages: Some(vec![]), ..Response::default() });
}

#[test]
fn recv_without_max_still_parses_and_unknown_fields_are_ignored() {
    // Protocol 3's full line has no `max`.
    let old = fixtures(include_str!("../fixtures/protocol-3.jsonl"));
    let line = &old.iter().find(|(n, _)| n == "request recv full").unwrap().1;
    assert!(matches!(serde_json::from_str::<Request>(line).unwrap(), Request::Recv { max: None, .. }));
    // An old daemon ignores `max` the same way: serde skips fields it doesn't know.
    let r: Request = serde_json::from_str(r#"{"op":"recv","max":64,"future":1}"#).unwrap();
    assert!(matches!(r, Request::Recv { max: Some(64), .. }));
}

#[test]
fn a_note_with_no_authors_or_checkboxes_is_sent_without_them() {
    let note = Note { started_by: None, edited_by: None, checked: 0, boxes: 0, ..full_note() };
    let line = serde_json::to_string(&note).unwrap();
    assert!(!line.contains("started_by") && !line.contains("edited_by"), "{line}");
    assert_eq!(serde_json::from_str::<Note>(&line).unwrap(), note);
    let bare = r#"{"file":"a.md","title":"A","started_at":1,"edited_at":2}"#;
    assert_eq!(serde_json::from_str::<Note>(bare).unwrap(), Note { file: "a.md".into(), title: "A".into(), started_at: 1, edited_at: 2, ..note });
}

#[test]
fn a_note_save_from_a_client_parses() {
    let line = r#"{"op":"note_save","dir":"/home/user/project","file":"plan.md","base":"a","text":"b"}"#;
    let want = Request::NoteSave { dir: "/home/user/project".into(), file: "plan.md".into(), base: "a".into(), text: "b".into() };
    assert_eq!(serde_json::from_str::<Request>(line).unwrap(), want);
    let list: Request = serde_json::from_str(r#"{"op":"note_list","dirs":[]}"#).unwrap();
    assert_eq!(list, Request::NoteList { dirs: vec![] });
}

#[test]
fn a_note_error_reads_from_its_text() {
    assert_eq!(note_error("no such note: x").kind(), ErrorKind::NotFound);
    assert_eq!(note_error("bad request: unknown variant").kind(), ErrorKind::InvalidInput);
    assert_eq!(note_error("Permission denied").kind(), ErrorKind::Other);
    let missing = note_failure(&std::io::Error::new(ErrorKind::NotFound, "plan.md"));
    assert_eq!(missing.error.as_deref(), Some("no such note: plan.md"));
    assert_eq!(note_failure(&std::io::Error::other("disk full")).error.as_deref(), Some("disk full"));
}
