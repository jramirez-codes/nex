//! The records here are as OpenCode 2.4.4 prints them, with made-up titles.

use super::*;
use crate::clis::{CLAUDE, OPENCODE};
use crate::proto::Status;

/// Base64 of `New session - 2026-01-01T00:00:00.000Z`, `fix the tests` and `other work`.
const NEW: &str = "TmV3IHNlc3Npb24gLSAyMDI2LTAxLTAxVDAwOjAwOjAwLjAwMFo=";
const FIX: &str = "Zml4IHRoZSB0ZXN0cw==";
const OTHER: &str = "b3RoZXIgd29yaw==";

fn after(oscs: &[&str]) -> ProgramStatus {
    let mut s = ProgramStatus::default();
    oscs.iter().for_each(|o| s.osc(o.as_bytes()));
    s
}

fn rec(state: &str, id: &str, title: &str) -> String {
    format!("7501;state={state}:id={id}:app=opencode:title={title}")
}

const IDLE: &str = "7501;state=idle:app=opencode";

/// The status and conversation reported.
fn said(s: &ProgramStatus) -> (Option<Status>, Option<String>) {
    let r = s.report(OPENCODE).expect("it reports");
    (r.status.as_deref().and_then(Status::from_claude), r.session_id)
}

fn ses(id: &str) -> Option<String> {
    Some(id.into())
}

#[test]
fn a_turn_from_start_to_end() {
    let mut s = after(&["7501;?"]);
    assert!(!s.up());
    assert_eq!(s.report(OPENCODE), None);
    s.osc(IDLE.as_bytes());
    s.osc(b"0;OpenCode");
    assert!(s.up());
    assert_eq!(said(&s), (Some(Status::Idle), None), "no conversation yet");
    let steps = [
        (format!("7501;state=working:app=opencode:title={NEW}"), Status::Idle),
        (rec("working", "ses_1", NEW), Status::Idle),
        ("0;OpenCode".into(), Status::Working),
        ("0;OC | fix the tests".into(), Status::Working),
        (rec("working", "ses_1", FIX), Status::Working),
        (format!("7501;state=blocked:id=ses_1:kind=permission:app=opencode:title={FIX}:msg=eA=="), Status::NeedsYou),
        (rec("working", "ses_1", FIX), Status::Working),
        ("7501;state=clear:id=ses_1".into(), Status::Idle),
        (IDLE.into(), Status::Idle),
    ];
    for (osc, want) in steps {
        s.osc(osc.as_bytes());
        assert_eq!(said(&s).0, Some(want), "after {osc}");
    }
    assert_eq!(said(&s).1, ses("ses_1"), "the conversation is kept once it is idle");
    assert_eq!(s.report(CLAUDE), None, "it isn't Claude Code's");
    s.osc(b"7501;state=clear");
    assert!(!s.up() && s.report(OPENCODE).is_none(), "it has quit");
}

/// A second window in the same folder has the first one's session as a tab.
#[test]
fn another_windows_session_is_not_this_ones() {
    let mut s = after(&[IDLE, "0;OpenCode", &format!("7501;state=blocked:app=opencode:title={OTHER}"), &rec("blocked", "ses_2", OTHER)]);
    assert_eq!(said(&s), (Some(Status::Idle), None));
    assert!(!s.blocked(OPENCODE));
    // Its own turn beside it.
    s.osc(b"0;OC | fix the tests");
    s.osc(rec("working", "ses_1", FIX).as_bytes());
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
    // Switching to that tab makes it this window's too, and it stays so.
    s.osc(b"0;OC | other work");
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_2")));
    s.osc(b"0;OC | fix the tests");
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_1")));
    assert!(s.blocked(OPENCODE));
}

/// A window on its start screen while another begins a conversation that has no title yet, or
/// one with the same title as its own.
#[test]
fn a_session_that_only_looks_like_its_own_is_not() {
    let mut s = after(&[IDLE, "0;OpenCode", &rec("working", "ses_2", NEW), &rec("working", "ses_2", FIX)]);
    assert_eq!(said(&s), (Some(Status::Idle), None));
    s.osc(b"7501;state=clear:id=ses_2");
    // Its own: it prints its title again.
    for osc in [rec("working", "ses_1", NEW), "0;OpenCode".into(), "0;OC | fix the tests".into(), rec("working", "ses_1", FIX)] {
        s.osc(osc.as_bytes());
    }
    s.osc(b"7501;state=clear:id=ses_1");
    assert_eq!(said(&s), (Some(Status::Idle), ses("ses_1")));
    s.osc(rec("blocked", "ses_2", FIX).as_bytes());
    assert_eq!(said(&s), (Some(Status::Idle), ses("ses_1")), "the other of the same name");
    s.osc(rec("working", "ses_1", FIX).as_bytes());
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
}

#[test]
fn with_titles_off_the_summary_counts() {
    let s = after(&[IDLE, &format!("7501;state=working:app=opencode:title={FIX}"), &rec("working", "ses_1", FIX)]);
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
}

#[test]
fn junk_is_nothing() {
    let s = after(&["7501;", "7501;state=dancing:app=opencode", "7501;state=working", "7;file:///x"]);
    assert_eq!(s.report(OPENCODE), None, "no app named");
    let s = after(&[IDLE, &rec("working", "--prompt", FIX), &rec("working", "a b", FIX)]);
    assert_eq!(said(&s), (Some(Status::Idle), None), "an id that can't go on a command line");
    assert_eq!(after(&["7501;state=idle:app=vim"]).report(OPENCODE), None);
}

#[test]
fn base64_text() {
    assert_eq!(base64(FIX).as_deref(), Some("fix the tests"));
    assert_eq!(base64("4pyz").as_deref(), Some("✳"));
    assert_eq!(base64(""), Some(String::new()));
    assert_eq!(base64("a b"), None);
    assert_eq!(base64("/w=="), None, "not text");
}
