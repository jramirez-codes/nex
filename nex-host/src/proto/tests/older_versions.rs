//! What an older or newer version sends: it still parses, and unknown words are tolerated.

use crate::proto::*;

use super::pinned::{requests, responses};
use super::{fixtures, session, value};

#[test]
fn protocol_2_sessions_still_parse() {
    let old = r#"{"id":"a","kind":"claude","name":"n","cwd":"/","argv":[],"pid":1,"started":0,"last_output":0,"last_input":0,"status":"idle"}"#;
    let s: Session = serde_json::from_str(old).unwrap();
    assert_eq!((s.parent, s.role, s.last_message), (None, None, 0));
    assert!(s.subagents.is_empty());
}

#[test]
fn protocol_3_lines_still_parse() {
    // What protocol 3 said: today's values, but for its own version line, and without
    // sleeping sessions, batches or mail, which it didn't have.
    let mut requests = requests();
    requests.retain(|(n, _)| *n != "request recv batch" && !n.starts_with("request note "));
    let mut responses = responses();
    responses.retain(|(n, _)| {
        !["response sessions sleeping", "response received a batch", "response sessions with mail", "response no such note"].contains(n)
            && !n.starts_with("response note")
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
fn protocol_4_lines_still_parse() {
    // What protocol 4 said: today's values, but for its own version line, and without the
    // note requests or mail, which it didn't have.
    let mut requests = requests();
    requests.retain(|(n, _)| !n.starts_with("request note "));
    let mut responses = responses();
    responses.retain(|(n, _)| !n.starts_with("response note") && !["response sessions with mail", "response no such note"].contains(n));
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
fn a_watch_line_without_mail_parses_and_unknown_mail_is_tolerated() {
    let r: Response = serde_json::from_str(r#"{"ok":true,"sessions":[],"home":"/home/u"}"#).unwrap();
    assert!(r.mail.is_empty());
    let line = r#"{"ok":true,"sessions":[],"mail":[{"id":"m1","from":"a","to":"b","kind":"handoff","verdict":"maybe","sent":0}]}"#;
    let r: Response = serde_json::from_str(line).unwrap();
    assert_eq!((r.mail[0].kind, r.mail[0].verdict), (MessageKind::Unknown, Some(Verdict::Unknown)));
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
