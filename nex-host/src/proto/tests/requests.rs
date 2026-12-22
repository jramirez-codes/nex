//! Requests as JSON: their tags, where their fields sit, and the frames they travel in.

use crate::proto::*;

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
fn a_note_save_from_a_client_parses() {
    let line = r#"{"op":"note_save","dir":"/home/user/project","file":"plan.md","base":"a","text":"b"}"#;
    let want = Request::NoteSave { dir: "/home/user/project".into(), file: "plan.md".into(), base: "a".into(), text: "b".into() };
    assert_eq!(serde_json::from_str::<Request>(line).unwrap(), want);
    let list: Request = serde_json::from_str(r#"{"op":"note_list","dirs":[]}"#).unwrap();
    assert_eq!(list, Request::NoteList { dirs: vec![] });
}

#[test]
fn frames_carry_their_length() {
    assert_eq!(frame(FRAME_INPUT, b"hi"), vec![0, 0, 0, 0, 2, b'h', b'i']);
    assert_eq!(resize_frame(120, 40), vec![1, 0, 0, 0, 4, 0, 120, 0, 40]);
}
