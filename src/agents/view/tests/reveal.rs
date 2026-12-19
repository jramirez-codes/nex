//! Holding or right-clicking a row to scroll its cut-off lines into view.

use super::frame::on_row;
use super::*;
use crate::agents::view::reveal::Held;

/// A held line too long for its room scrolls to its end and back, pausing at each; one that
/// fits never moves; with animations off a held line shows its end.
#[test]
fn a_held_line_scrolls_to_its_end_and_back_and_one_that_fits_stays_put() {
    use crate::agents::view::reveal::offset;
    for t in [0.0, 0.5, 1.0, 3.0, 10.0] {
        assert_eq!(offset(t, 0.0, true), 0.0, "fits, at {t}");
        assert_eq!(offset(t, -20.0, true), 0.0, "room to spare, at {t}");
    }
    assert_eq!(offset(0.02, 120.0, true), 0.0, "a blink before it moves");
    // Then it's off at once: a few points along within a frame or two, not creeping.
    assert!(offset(0.1, 120.0, true) > 4.0, "a slow start: {}", offset(0.1, 120.0, true));
    let mid = offset(1.1, 120.0, true);
    assert!(mid > 0.0 && mid < 120.0, "on its way: {mid}");
    // 120 points at 60 a second: at its end from 2.1 s, held there (long enough to read),
    // then back.
    assert_eq!(offset(2.2, 120.0, true), 120.0);
    assert_eq!(offset(2.6, 120.0, true), 120.0);
    let back = offset(3.7, 120.0, true);
    assert!(back > 0.0 && back < 120.0, "on its way back: {back}");
    assert_eq!(offset(5.0, 120.0, true), 0.0, "home, held a moment there");
    assert!(offset(5.5, 120.0, true) > 0.0, "and round again");
    assert_eq!(offset(0.0, 120.0, false), 120.0, "animations off: its end, still");
}

/// Holding a row whose name is cut off scrolls it into view for as long as the finger stays;
/// lifting it snaps the line back, opens nothing and scrolls nothing, even after the finger
/// wandered. A row whose words fit doesn't move while held, and a tap still opens.
#[test]
fn holding_a_row_scrolls_its_cut_off_task_until_the_finger_lifts() {
    let ctx = reveal_ctx();
    let mut long = agent(1, None);
    long.name = "Rework how the tracker reconciles remote panes with the transcripts they follow, and then some more besides that".into();
    // Enough rows that the list could scroll.
    let agents = Agents::new(std::iter::once(long).chain((2..30).map(|p| agent(p, None))).collect());
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    for _ in 0..3 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let at = on_row(&pane, 1);

    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Start, at);
    let start = time;
    // Moving within half a second of the first touch: held a third of a second, then off.
    while time - start < 0.5 {
        touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Move, at);
    }
    let r = pane.view.reveal.expect("a half-second hold reveals");
    assert!(r.shifted > 0.0, "still not moving half a second after the touch ({:.2} s held)", time - r.since);
    for _ in 0..10 {
        touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Move, at);
    }
    let r = pane.view.reveal.expect("still held");
    assert!(r.since - start < 0.45, "the hold restarted at egui's long press: {}", r.since - start);
    assert_eq!((r.held, r.touch), (Held::Row(key(1)), true));
    // How far it is at any one moment depends on how much is cut off (the system's font):
    // it may be home, pausing, when looked at. Somewhere along the way it's moved.
    let mut most = 0.0_f32;
    for _ in 0..30 {
        touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Move, at);
        most = most.max(pane.view.reveal.expect("still held").shifted);
    }
    assert!(most > 0.0, "the cut-off name scrolls along");
    // The finger drifts up the list while it holds: the list stays where it is.
    for k in 1..=10 {
        touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Move, at - Vec2::new(0.0, 20.0 * k as f32));
    }
    assert!(pane.view.reveal.is_some(), "still held");
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::End, at - Vec2::new(0.0, 200.0));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(pane.view.reveal, None, "lifting the finger snaps it back");
    assert!(pane.requests.is_empty(), "and the hold opened nothing");
    assert_eq!(pane.scroll.pos, 0.0, "nor scrolled the list");

    // A short name held: revealed, but nothing moves.
    let at2 = on_row(&pane, 2);
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Start, at2);
    for _ in 0..50 {
        touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Move, at2);
    }
    let r = pane.view.reveal.expect("held");
    assert_eq!((r.held, r.shifted), (Held::Row(key(2)), 0.0), "its name fits: it stays put");
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::End, at2);
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.requests.is_empty() && pane.view.reveal.is_none());

    // Let go after the hold took but before egui's own long press: still no tap.
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Start, at);
    for _ in 0..10 {
        touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Move, at);
    }
    assert!(pane.view.reveal.is_some(), "held half a second");
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::End, at);
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.requests.is_empty() && pane.view.reveal.is_none(), "a short hold opened the agent");

    // A tap still opens the agent.
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::Start, at);
    touch(&ctx, &mut pane, &agents, &mut time, egui::TouchPhase::End, at);
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(key(1))]);
    assert_eq!(pane.view.reveal, None);
}

/// On a desktop a right click on an open team's member row reveals its cut-off task, until
/// the next press; it opens nothing, and a click after it opens the member as ever.
#[test]
fn a_right_click_reveals_a_member_rows_cut_off_task_until_the_next_press() {
    let ctx = reveal_ctx();
    let mut lead = agent(1, None);
    lead.kind = AgentKind::Pipeline;
    let mut build = helper(2, "build", Some("build"), 10);
    build.name = "Teach the agents view to scroll a held row's cut-off task and folder into view, then snap it back when the finger lifts off the glass again, and keep going".into();
    build.task = Some(build.name.clone());
    let short = helper(3, "merge", Some("merge"), 20);
    let agents = Agents::new(vec![lead, build, short]);
    let mut pane = AgentsPane::new();
    pane.expanded.insert(key(1));
    let mut time = 0.0;
    for _ in 0..3 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let at = on_row(&pane, 2);
    let right = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE };
    for events in [vec![egui::Event::PointerMoved(at)], vec![right(at, true)], vec![right(at, false)]] {
        frame(&ctx, &mut pane, &agents, &mut time, events);
    }
    assert_eq!(pane.view.reveal.map(|r| (r.held, r.touch)), Some((Held::Row(key(2)), false)));
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert!(pane.view.reveal.unwrap().shifted > 0.0, "its task scrolls along");
    assert!(pane.requests.is_empty(), "a right click opens nothing");

    // The short one's row fits: it stays put.
    let at3 = on_row(&pane, 3);
    for events in [vec![egui::Event::PointerMoved(at3)], vec![right(at3, true)], vec![right(at3, false)]] {
        frame(&ctx, &mut pane, &agents, &mut time, events);
    }
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!(pane.view.reveal.map(|r| (r.held, r.shifted)), Some((Held::Row(key(3)), 0.0)));

    // The pointer leaving ends it too.
    frame(&ctx, &mut pane, &agents, &mut time, vec![egui::Event::PointerGone]);
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(pane.view.reveal, None);

    // A click opens the member as ever.
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![crate::agents::Request::Focus(key(2))]);
}
