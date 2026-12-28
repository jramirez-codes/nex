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
    oscs.iter().for_each(|o| s.osc(o.as_bytes(), || None));
    s
}

fn rec(state: &str, id: &str, title: &str) -> String {
    format!("7501;state={state}:id={id}:app=opencode:title={title}")
}

const IDLE: &str = "7501;state=idle:app=opencode";

/// The status and conversation reported.
fn said(s: &ProgramStatus) -> (Option<Status>, Option<String>) {
    let r = s.report(OPENCODE, None, &[]).expect("it reports");
    (r.status.as_deref().and_then(Status::from_claude), r.session_id)
}

fn ses(id: &str) -> Option<String> {
    Some(id.into())
}

#[test]
fn a_turn_from_start_to_end() {
    let mut s = after(&["7501;?"]);
    assert!(!s.up(None));
    assert_eq!(s.report(OPENCODE, None, &[]), None);
    s.osc(IDLE.as_bytes(), || None);
    s.osc(b"0;OpenCode", || None);
    assert!(s.up(None));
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
        s.osc(osc.as_bytes(), || None);
        assert_eq!(said(&s).0, Some(want), "after {osc}");
    }
    assert_eq!(said(&s).1, ses("ses_1"), "the conversation is kept once it is idle");
    assert_eq!(s.report(CLAUDE, None, &[]), None, "it isn't Claude Code's");
    s.osc(b"7501;state=clear", || None);
    assert!(!s.up(None) && s.report(OPENCODE, None, &[]).is_none(), "it has quit");
}

/// A second window in the same folder has the first one's session as a tab.
#[test]
fn another_windows_session_is_not_this_ones() {
    let mut s = after(&[IDLE, "0;OpenCode", &format!("7501;state=blocked:app=opencode:title={OTHER}"), &rec("blocked", "ses_2", OTHER)]);
    assert_eq!(said(&s), (Some(Status::Idle), None));
    assert!(!s.asking(None));
    // Its own turn beside it.
    s.osc(b"0;OC | fix the tests", || None);
    s.osc(rec("working", "ses_1", FIX).as_bytes(), || None);
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
    // Switching to that tab makes it this window's too, and it stays so.
    s.osc(b"0;OC | other work", || None);
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_2")));
    s.osc(b"0;OC | fix the tests", || None);
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_1")));
    assert!(s.asking(None));
}

/// A window on its start screen while another begins a conversation that has no title yet, or
/// one with the same title as its own. A message still waits: it can't be sure.
#[test]
fn a_session_that_only_looks_like_its_own_is_not() {
    let mut s = after(&[IDLE, "0;OpenCode", &rec("blocked", "ses_2", NEW)]);
    assert_eq!(said(&s), (Some(Status::Idle), None));
    assert!(s.asking(None));
    s.osc(rec("blocked", "ses_2", FIX).as_bytes(), || None);
    assert_eq!((said(&s), s.asking(None)), ((Some(Status::Idle), None), false), "its title isn't this window's");
    s.osc(b"7501;state=clear:id=ses_2", || None);
    // Its own: it prints its title again.
    for osc in [rec("working", "ses_1", NEW), "0;OpenCode".into(), "0;OC | fix the tests".into(), rec("working", "ses_1", FIX)] {
        s.osc(osc.as_bytes(), || None);
    }
    s.osc(b"7501;state=clear:id=ses_1", || None);
    assert_eq!(said(&s), (Some(Status::Idle), ses("ses_1")));
    s.osc(rec("blocked", "ses_2", FIX).as_bytes(), || None);
    assert_eq!(said(&s), (Some(Status::Idle), ses("ses_1")), "the other of the same name");
    assert!(s.asking(None));
    s.osc(rec("working", "ses_1", FIX).as_bytes(), || None);
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
}

/// Two windows in one folder, both in a first turn with no title yet.
#[test]
fn two_untitled_first_turns() {
    // The other began first.
    let mut s = after(&[IDLE, "0;OpenCode", &rec("working", "ses_2", NEW), &rec("working", "ses_1", NEW), "0;OpenCode"]);
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
    s.osc(rec("blocked", "ses_1", NEW).as_bytes(), || None);
    assert_eq!((said(&s), s.asking(None)), ((Some(Status::NeedsYou), ses("ses_1")), true));
    // The other began second: the title printed again for any reason doesn't make it this one's.
    let s = after(&[
        IDLE,
        "0;OpenCode",
        &rec("working", "ses_1", NEW),
        "0;OpenCode",
        &rec("working", "ses_2", NEW),
        "0;OpenCode",
        &rec("blocked", "ses_2", NEW),
        "7501;state=clear:id=ses_1",
        "0;OpenCode",
    ]);
    assert_eq!(said(&s), (Some(Status::Idle), ses("ses_1")));
    assert!(s.asking(None), "a message waits all the same");
}

/// Started with `--session` on a conversation with no title: its own title comes only before
/// the records, but its command line says which it is on.
#[test]
fn the_session_it_was_started_with_is_its_own() {
    let argv = ["opencode", "--session", "ses_1"].map(String::from);
    let s = after(&["7501;?", IDLE, "0;OpenCode", "0;OpenCode", &rec("working", "ses_1", NEW), &rec("blocked", "ses_1", NEW)]);
    let r = s.report(OPENCODE, None, &argv).unwrap();
    assert_eq!((r.status.as_deref(), r.session_id.as_deref()), (Some("blocked"), Some("ses_1")));
    assert!(s.asking(None));
}

#[test]
fn of_several_with_its_title_the_newest_is_its_own() {
    let s = after(&[IDLE, "0;OpenCode", &rec("working", "ses_2", FIX), &rec("blocked", "ses_1", FIX), "0;OC | fix the tests"]);
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_1")));
}

/// Nothing a program said is taken for what the next one in the terminal says.
#[test]
fn it_goes_with_the_program_that_said_it() {
    let turn = [IDLE.to_string(), "0;OC | fix the tests".into(), rec("blocked", "ses_1", FIX)];
    let by = |group: u32| {
        let mut s = ProgramStatus::default();
        turn.iter().for_each(|o| s.osc(o.as_bytes(), || Some(group)));
        s
    };
    let mut s = by(7);
    assert!(s.asking(Some(7)) && s.up(Some(7)));
    assert!(!s.asking(Some(8)) && !s.up(Some(8)) && s.report(OPENCODE, Some(8), &[]).is_none(), "killed, and another runs");
    s.osc(b"0;~/dev", || Some(1));
    s.osc(IDLE.as_bytes(), || Some(8));
    s.osc(b"0;OpenCode", || Some(8));
    let r = s.report(OPENCODE, Some(8), &[]).unwrap();
    assert_eq!((r.status.as_deref(), r.session_id), (Some("idle"), None));
    // Where the group can't be told, what OpenCode prints first says it has started.
    let mut s = by(7);
    s.osc(b"7501;?", || None);
    assert!(!s.up(None) && s.report(OPENCODE, None, &[]).is_none());
    // And an idle summary, that nothing is under way.
    let mut s = by(7);
    s.osc(IDLE.as_bytes(), || Some(7));
    assert_eq!(said(&s).0, Some(Status::Idle));
}

/// Stopped with Ctrl+Z while it asks, another program used, and back with `fg`: OpenCode
/// doesn't say it again.
#[test]
fn a_stopped_one_asks_again_once_it_is_back() {
    let mut s = ProgramStatus::default();
    for osc in ["7501;?".to_string(), IDLE.into(), "0;OC | fix the tests".into(), rec("blocked", "ses_1", FIX)] {
        s.osc(osc.as_bytes(), || Some(7));
    }
    s.osc(b"0;u@host: ~", || Some(1));
    s.osc(b"0;vim", || Some(9));
    assert!(!s.asking(Some(1)) && !s.asking(Some(9)) && s.report(OPENCODE, Some(1), &[]).is_none());
    assert!(s.asking(Some(7)) && s.up(Some(7)));
    let r = s.report(OPENCODE, Some(7), &[]).unwrap();
    assert_eq!((r.status.as_deref(), r.session_id.as_deref()), (Some("blocked"), Some("ses_1")));
    // It goes on from there.
    s.osc(b"7501;state=clear:id=ses_1", || Some(7));
    assert!(!s.asking(Some(7)));
    assert_eq!(s.report(OPENCODE, Some(7), &[]).unwrap().session_id.as_deref(), Some("ses_1"));
    // Quitting, or a new one with the same number, ends it.
    s.osc(rec("blocked", "ses_1", FIX).as_bytes(), || Some(7));
    s.osc(b"0;u@host: ~", || Some(1));
    s.osc(b"7501;?", || Some(7));
    assert!(!s.asking(Some(7)) && s.report(OPENCODE, Some(7), &[]).is_none());
    // Only so many are kept.
    (10..100).for_each(|g| s.osc(IDLE.as_bytes(), || Some(g)));
    assert_eq!(s.aside.len(), MAX_ASIDE);
}

/// `/new` after a first conversation that never got a title.
#[test]
fn a_second_untitled_conversation_is_its_own_too() {
    let mut s = after(&[IDLE, "0;OpenCode", &rec("working", "ses_1", NEW), "0;OpenCode", "7501;state=clear:id=ses_1", IDLE, "0;OpenCode"]);
    s.osc(rec("working", "ses_3", NEW).as_bytes(), || None);
    assert_eq!(said(&s), (Some(Status::Idle), ses("ses_1")), "it could be another window's");
    s.osc(b"0;OpenCode", || None);
    s.osc(rec("blocked", "ses_3", NEW).as_bytes(), || None);
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_3")));
    // As 2.4.4 says it: the records twice, then the title.
    s.osc(b"7501;state=clear:id=ses_3", || None);
    let works = "7501;state=working:app=opencode";
    for osc in [IDLE, "0;OpenCode", works, &rec("working", "ses_4", NEW), works, &rec("working", "ses_4", NEW), "0;OpenCode"] {
        s.osc(osc.as_bytes(), || None);
    }
    s.osc(rec("blocked", "ses_4", NEW).as_bytes(), || None);
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_4")));
    // Another window's, which asks before this one prints its title again for some reason.
    s.osc(b"7501;state=clear:id=ses_4", || None);
    for osc in [IDLE, &rec("working", "ses_5", NEW), &rec("blocked", "ses_5", NEW), "0;OpenCode"] {
        s.osc(osc.as_bytes(), || None);
    }
    assert_eq!((said(&s), s.asking(None)), ((Some(Status::Idle), ses("ses_4")), true));
}

/// Titles turned off in OpenCode: the one the shell set before says nothing.
#[test]
fn a_title_set_before_it_started_is_not_its_own() {
    let mut s = ProgramStatus::default();
    s.osc(b"0;u@host: ~", || Some(1));
    assert!(!s.up(Some(7)));
    for osc in [IDLE.to_string(), rec("blocked", "ses_1", FIX), "7501;state=blocked:app=opencode".into()] {
        s.osc(osc.as_bytes(), || Some(7));
    }
    let r = s.report(OPENCODE, Some(7), &[]).unwrap();
    assert_eq!((r.status.as_deref(), r.session_id.as_deref()), (Some("blocked"), Some("ses_1")));
    assert!(s.asking(Some(7)));
}

#[test]
fn only_so_many_sessions_are_kept() {
    let mut s = after(&[IDLE, "0;OC | fix the tests", &rec("blocked", "ses_1", FIX)]);
    (0..500).for_each(|i| s.osc(rec("working", &format!("ses_x{i}"), OTHER).as_bytes(), || None));
    assert_eq!(s.now.pending.len(), MAX_PENDING);
    assert_eq!(said(&s), (Some(Status::NeedsYou), ses("ses_1")), "its own stays");
}

#[test]
fn with_titles_off_the_summary_counts() {
    let s = after(&[IDLE, &format!("7501;state=working:app=opencode:title={FIX}"), &rec("working", "ses_1", FIX)]);
    assert_eq!(said(&s), (Some(Status::Working), ses("ses_1")));
}

#[test]
fn junk_is_nothing() {
    let s = after(&["7501;", "7501;state=dancing:app=opencode", "7501;state=working", "7;file:///x"]);
    assert_eq!(s.report(OPENCODE, None, &[]), None, "no app named");
    let s = after(&[IDLE, &rec("working", "--prompt", FIX), &rec("working", "a b", FIX)]);
    assert_eq!(said(&s), (Some(Status::Idle), None), "an id that can't go on a command line");
    assert_eq!(after(&["7501;state=idle:app=vim"]).report(OPENCODE, None, &[]), None);
}

#[test]
fn base64_text() {
    assert_eq!(base64(FIX).as_deref(), Some("fix the tests"));
    assert_eq!(base64("4pyz").as_deref(), Some("✳"));
    assert_eq!(base64(""), Some(String::new()));
    assert_eq!(base64("a b"), None);
    assert_eq!(base64("/w=="), None, "not text");
}
