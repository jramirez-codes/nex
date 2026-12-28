//! A session: its JSON, what status it shows, and a pipeline's title.

use crate::proto::session::TITLE_EVENT_MAX;
use crate::proto::*;

use super::session;

#[test]
fn sessions_round_trip() {
    let mut s = session();
    s.claude = Some(Claude { status: Some("busy".into()), ..Claude::default() });
    let r = Response::sessions(vec![s]);
    let back: Response = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back, r);
}

#[test]
fn the_times_on_a_usage_limit_are_optional() {
    // One with none looks the same to an older client, and an older daemon's line has none.
    let line = serde_json::to_string(&session()).unwrap();
    assert!(!line.contains("limited"), "{line}");
    assert_eq!(serde_json::from_str::<Session>(&line).unwrap(), session());
    let limited = Session { limited: vec![LimitedSpan { from: 1, to: Some(5) }, LimitedSpan { from: 7, to: None }], ..session() };
    let line = serde_json::to_string(&limited).unwrap();
    assert!(line.contains(r#""limited":[{"from":1,"to":5},{"from":7}]"#), "{line}");
    assert_eq!(serde_json::from_str::<Session>(&line).unwrap(), limited);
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
