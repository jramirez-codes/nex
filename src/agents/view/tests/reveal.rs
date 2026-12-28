//! Holding or right-clicking a row to scroll its cut-off lines into view.

use super::frame::on_row;
use super::*;
use crate::agents::view::state::reveal::Held;

/// A held line too long for its room scrolls to its end and back, pausing at each; one that
/// fits never moves; with animations off a held line shows its end.
#[test]
fn a_held_line_scrolls_to_its_end_and_back_and_one_that_fits_stays_put() {
    use crate::agents::view::state::reveal::offset;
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
    // Sorted before `a2`, so its card is the first, on screen.
    long.name = "a1 reworks how the tracker reconciles remote panes with the transcripts they follow, and then some more besides that".into();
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

/// [`frame`] at `width`, with `events`, returning what it drew.
fn shapes_of(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    width: f32,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))),
        time: Some(*time),
        events,
        ..Default::default()
    };
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(
                ui,
                ui.painter(),
                rect,
                PaintArgs {
                    pane: 1,
                    focused: true,
                    c: &theme,
                    agents,
                    traffic: &Traffic::default(),
                    notes: &[],
                    viewing: &Viewing::default(),
                    project_notes: &crate::project_notes::Library::new(),
                    open_note: None,
                },
            );
        });
    })
    .shapes
}

/// Where the text starting with `start` is drawn, and how wide (all of it, cut off or not).
fn text_at(shapes: &[egui::epaint::ClippedShape], start: &str) -> Option<(f32, f32, String)> {
    fn walk(s: &egui::Shape, start: &str, out: &mut Option<(f32, f32, String)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, start, out)),
            egui::Shape::Text(t) if t.galley.text().starts_with(start) => {
                *out = Some((t.pos.x, t.galley.size().x, t.galley.text().to_string()));
            }
            _ => {}
        }
    }
    let mut out = None;
    shapes.iter().for_each(|s| walk(&s.shape, start, &mut out));
    out
}

/// Holding a card with the mouse (or a finger) scrolls every cut-off line, not just its
/// title: its task on line 2, a member's meta line, a pipeline's task. Each returns to its
/// ellipsis when let go, and the hold opens nothing.
#[test]
fn holding_a_card_scrolls_its_cut_off_task_meta_and_a_pipelines_lines_and_release_restores_them() {
    const TASK: &str = "Rework how the tracker reconciles remote panes with the transcripts they follow";
    const FOLDER: &str = "a-very-long-worktree-folder-name-for-the-reviewer-of-the-tracker-rework";
    const EVENT: &str = "build-2 is reworking how the tracker reconciles remote panes with transcripts";
    let mut lead = agent(1, None);
    lead.session = Some("tracker".into());
    lead.task = Some(TASK.into());
    let mut member = helper(2, "reviewer", None, 2);
    member.cwd = Some(std::path::PathBuf::from(format!("/home/u/code/{FOLDER}")));
    let mut run = pipeline(3, Status::Working);
    run.task = Some(nex_host::proto::pipeline_title("2 building", EVENT));
    const TITLE: &str = "Untangle the tracker's pane bookkeeping, a title far too long for its card";
    let mut titled = agent(4, None);
    titled.name = TITLE.into();
    let agents = Agents::new(vec![lead, member, run, titled]);
    let width = 360.0;
    // The mouse on a card's cut-off task, a pipeline's cut-off event and a card's cut-off
    // title (left button, no touch); a finger on a member's cut-off meta.
    for (n, text, touch_it) in [(1, TASK, false), (2, FOLDER, true), (3, EVENT, false), (4, TITLE, false)] {
        let ctx = reveal_ctx();
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        for _ in 0..4 {
            shapes_of(&ctx, &mut pane, &agents, &mut time, width, vec![]);
        }
        let at = super::frame::on_row(&pane, n);
        let rest =
            text_at(&shapes_of(&ctx, &mut pane, &agents, &mut time, width, vec![]), &text[..12]).unwrap_or_else(|| panic!("a{n}: {text:?} drawn"));
        let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        // A finger comes as egui-winit sends it: a touch with the pointer.
        let finger = |phase: egui::TouchPhase| {
            let mut ev = vec![egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None }];
            match phase {
                egui::TouchPhase::Start => ev.extend([egui::Event::PointerMoved(at), press(true)]),
                egui::TouchPhase::Move => ev.push(egui::Event::PointerMoved(at)),
                _ => ev.extend([press(false), egui::Event::PointerGone]),
            }
            ev
        };
        let down = if touch_it { finger(egui::TouchPhase::Start) } else { vec![egui::Event::PointerMoved(at), press(true)] };
        let held = if touch_it { finger(egui::TouchPhase::Move) } else { vec![] };
        shapes_of(&ctx, &mut pane, &agents, &mut time, width, down);
        // Held: the line slides left, drawn whole, over time.
        let mut least = rest.0;
        for _ in 0..60 {
            let shapes = shapes_of(&ctx, &mut pane, &agents, &mut time, width, held.clone());
            if let Some((x, _, _)) = text_at(&shapes, &text[..12]) {
                least = least.min(x);
            }
        }
        assert!(pane.view.reveal.is_some_and(|r| r.held == Held::Row(key(n))), "a{n}: held");
        assert!(least < rest.0 - 20.0, "a{n}: {text:?} scrolls while held: from {} to {least}", rest.0);
        let up = if touch_it { finger(egui::TouchPhase::End) } else { vec![press(false)] };
        shapes_of(&ctx, &mut pane, &agents, &mut time, width, up);
        let after = text_at(&shapes_of(&ctx, &mut pane, &agents, &mut time, width, vec![]), &text[..12]).expect("drawn");
        assert_eq!(pane.view.reveal, None, "a{n}: let go");
        assert_eq!((after.0, after.2.ends_with('\u{2026}') || after.1 <= rest.1 + 0.5), (rest.0, true), "a{n}: back to its ellipsis");
        assert!(pane.requests.is_empty(), "a{n}: the hold opened nothing: {:?}", pane.requests);
    }
}
