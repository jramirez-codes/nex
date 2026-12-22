//! Responses: the builders, and the failures read back from their text.

use std::io::ErrorKind;

use crate::notes::Note;
use crate::proto::*;

use super::full_note;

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
fn builders_match_hand_built_responses() {
    assert_eq!(Response::ok().with_id("a"), Response { ok: true, id: Some("a".into()), ..Response::default() });
    assert_eq!(Response::ok().with_text("t"), Response { ok: true, text: Some("t".into()), ..Response::default() });
    assert_eq!(Response::ok().with_messages(vec![]), Response { ok: true, messages: Some(vec![]), ..Response::default() });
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

#[test]
fn a_note_with_no_authors_or_checkboxes_is_sent_without_them() {
    let note = Note { started_by: None, edited_by: None, checked: 0, boxes: 0, ..full_note() };
    let line = serde_json::to_string(&note).unwrap();
    assert!(!line.contains("started_by") && !line.contains("edited_by"), "{line}");
    assert_eq!(serde_json::from_str::<Note>(&line).unwrap(), note);
    let bare = r#"{"file":"a.md","title":"A","started_at":1,"edited_at":2}"#;
    assert_eq!(serde_json::from_str::<Note>(bare).unwrap(), Note { file: "a.md".into(), title: "A".into(), started_at: 1, edited_at: 2, ..note });
}
