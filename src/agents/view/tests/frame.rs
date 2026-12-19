//! Whole frames: keys, clicks, links, motion, scrolling, notices and caching.

use super::*;
use crate::agents::{Request, Target};
use crate::ui::glide::set_animations;

/// An egui context with fonts and animations `on` or off.
pub(super) fn context(on: bool) -> egui::Context {
    let ctx = reveal_ctx();
    set_animations(&ctx, on);
    ctx
}

/// Frames until nothing moves any more (a second's worth).
pub(super) fn settle(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64) {
    for _ in 0..24 {
        frame(ctx, pane, agents, time, vec![]);
    }
}

/// The layout the pane last drew.
fn laid(pane: &AgentsPane) -> Arc<LaidOut> {
    Arc::clone(pane.view.laid.as_ref().expect("painted"))
}

/// Where the row of `k` is on screen (the body starts at the pane's top, and its content below
/// the notices).
pub(super) fn row_rect(pane: &AgentsPane, k: u64) -> Rect {
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key(k))).expect("a stop").1;
    r.translate(Vec2::new(0.0, pane.view.inset - pane.scroll.pos))
}

/// A point on the row of `k` clear of its chevron and links.
pub(super) fn on_row(pane: &AgentsPane, k: u64) -> Pos2 {
    row_rect(pane, k).left_top() + Vec2::new(120.0, 20.0)
}

/// Where the row of `k`'s chevron is.
fn chevron(pane: &AgentsPane, k: u64) -> Pos2 {
    let l = laid(pane);
    let at = l.rows.find(key(k)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("shown");
    let r = row_rect(pane, k);
    Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
}

/// The keys of the rows in the order the pane's stops go.
fn stops(pane: &AgentsPane) -> Vec<u64> {
    pane.targets.iter().map(|(Target::Row(k), _)| num(*k)).collect()
}

/// Where the row of `k` is drawn now, in content coordinates.
fn drawn_y(pane: &AgentsPane, time: f64, k: u64) -> f32 {
    pane.view.motion.rows.get(&key(k)).expect("drawn").y(time)
}

pub(super) fn with_status(mut a: Agent, status: Status) -> Agent {
    a.status = status;
    a
}

/// [`frame_with`] in a window `width` wide, returning the shapes drawn.
pub(super) fn frame_wide(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, width: f32) -> Vec<egui::epaint::ClippedShape> {
    frame_wide_with(ctx, pane, agents, time, width, &[])
}

/// [`frame_wide`], with host `notes` above the cards.
fn frame_wide_with(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    width: f32,
    notes: &[crate::ui::notice::Notice],
) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.05;
    let theme = Theme::from_config(&crate::config::Config::default());
    let input =
        egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0))), time: Some(*time), ..Default::default() };
    let viewing = Viewing::default();
    ctx.run(input, |ctx| {
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
            let rect = ui.max_rect();
            pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused: true, c: &theme, agents, notes, viewing: &viewing });
        });
    })
    .shapes
}

#[test]
fn a_host_notice_fades_out_once_the_host_is_back() {
    use crate::ui::notice::{FADE, Notice, Tone};
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let none = Viewing::default();
    let down = [Notice { key: "devbox".into(), title: "Not connected".into(), detail: "devbox \u{00b7} trying again".into(), tone: Tone::Warning }];
    for _ in 0..10 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    assert_eq!(pane.view.notices.update(time, &down, true), [(&down[0], 1.0)]);

    // The host is back: the notice stays while it fades, then goes.
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    let fading = pane.view.notices.update(time, &[], true);
    assert!(fading.len() == 1 && fading[0].1 > 0.0 && fading[0].1 < 1.0, "{fading:?}");
    let gone = time + FADE;
    while time < gone {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    }
    assert!(pane.view.notices.update(time, &[], true).is_empty());
}

/// A notice for the host `key`.
fn note(key: &str, title: &str, detail: &str) -> crate::ui::notice::Notice {
    crate::ui::notice::Notice { key: key.into(), title: title.into(), detail: detail.into(), tone: crate::ui::notice::Tone::Warning }
}

/// Press, move through `path` and release with the pointer, a frame each, then a frame at
/// rest, showing `notes`.
fn pointer_path(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, notes: &[crate::ui::notice::Notice], path: &[Pos2]) {
    let none = Viewing::default();
    let button = |at, pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    let (first, last) = (path[0], *path.last().unwrap());
    frame_with(ctx, pane, agents, time, vec![egui::Event::PointerMoved(first)], &none, notes);
    frame_with(ctx, pane, agents, time, vec![button(first, true)], &none, notes);
    for &at in &path[1..] {
        frame_with(ctx, pane, agents, time, vec![egui::Event::PointerMoved(at)], &none, notes);
    }
    frame_with(ctx, pane, agents, time, vec![button(last, false)], &none, notes);
    frame_with(ctx, pane, agents, time, vec![], &none, notes);
}

#[test]
fn the_first_card_sits_below_the_notices_at_rest() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None)]);
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    let old = row_rect(&pane, 1);
    let down = [note("devbox", "Not connected", "trying again")];
    for _ in 0..4 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let (_, card, _) = pane.view.drawn_notes[0].clone();
    assert!(row_rect(&pane, 1).top() >= card.bottom(), "{:?} under {card:?}", row_rect(&pane, 1));
    assert!(row_rect(&pane, 1).top() > old.top());

    // A click inside the notice, where the row used to be, goes nowhere.
    let selected = pane.selected;
    let at = Pos2::new(card.left() + 40.0, card.center().y);
    assert!(old.contains(Pos2::new(at.x, old.top() + 4.0)));
    pointer_path(&ctx, &mut pane, &list, &mut time, &down, &[at, at]);
    assert!(pane.requests.is_empty());
    assert_eq!(pane.selected, selected);
}

#[test]
fn the_list_scrolls_under_the_notices() {
    let ctx = context(false);
    let list = Agents::new((1..30).map(|p| agent(p, None)).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let notes = [note("devbox", "Update waiting", "devbox switches over when its agents finish")];
    frame_wide_with(&ctx, &mut pane, &list, &mut time, 800.0, &notes);
    let card = pane.view.drawn_notes[0].1;
    // Scrolled so a card's top is the notice's: what's under the notice doesn't hang on fonts.
    let k = 5;
    let offset = row_rect(&pane, k).top() - card.top();
    assert!(offset > 0.0, "the card starts below the notice at rest");
    pane.scroll.set(offset);
    let shapes = frame_wide_with(&ctx, &mut pane, &list, &mut time, 800.0, &notes);
    assert_eq!(pane.scroll.pos, offset);
    let row = row_rect(&pane, k);
    assert!((row.top() - card.top()).abs() < 0.5 && row.intersects(card), "{row:?} under {card:?}");

    // The card under the notice is drawn, and before the notice's own text.
    let flat = flat_shapes(&shapes);
    let title = flat.iter().position(|s| matches!(s, egui::Shape::Text(t) if t.galley.text() == "Update waiting")).expect("the notice's title");
    let under =
        flat.iter().position(|s| matches!(s, egui::Shape::Rect(r) if (r.rect.min - row.min).length() < 0.5 && (r.rect.max - row.max).length() < 0.5));
    assert!(under.is_some_and(|i| i < title), "{under:?} then {title}");
}

/// Every shape drawn, nested ones in their place, in the order they paint.
fn flat_shapes(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Shape> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

#[test]
fn the_close_dismisses_a_notice_and_the_list_glides_up() {
    use crate::ui::notice::FADE;
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None)]);
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    for _ in 0..6 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    }
    let bare = row_rect(&pane, 1).top();
    let down = [note("devbox", "Not connected", "trying again")];
    for _ in 0..10 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let under = row_rect(&pane, 1).top();
    assert!(under > bare + 20.0, "{under} {bare}");
    let selected = pane.selected;
    let close = pane.view.drawn_notes[0].2.center();

    let button = |pressed| egui::Event::PointerButton { pos: close, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(close)], &none, &down);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(true)], &none, &down);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(false)], &none, &down);
    // The notice keeps being passed; it fades anyway, and the list glides up as it does.
    let (mut tops, mut presence) = (vec![], vec![]);
    let end = time + FADE + 0.2;
    while time < end {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
        tops.push(row_rect(&pane, 1).top());
        presence.push(pane.view.notices.update(time, &down, true).first().map(|n| n.1));
    }
    assert!(presence.iter().any(|p| p.is_some_and(|p| p > 0.0 && p < 1.0)), "it fades: {presence:?}");
    assert!(tops.iter().any(|&t| t > bare + 1.0 && t < under - 1.0), "it glides: {tops:?}");
    assert!(tops.windows(2).all(|w| w[1] <= w[0] + 0.01), "{tops:?}");
    assert_eq!(*tops.last().unwrap(), bare);
    assert!(pane.view.drawn_notes.is_empty());
    assert_eq!(pane.selected, selected);
    assert!(pane.requests.is_empty());
}

#[test]
fn a_dismissed_notice_comes_back_when_it_changes() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None)]);
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    let down = [note("devbox", "Not connected", "trying again")];
    for _ in 0..4 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let close = pane.view.drawn_notes[0].2.center();
    pointer_path(&ctx, &mut pane, &list, &mut time, &down, &[close, close]);
    for _ in 0..4 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    assert!(pane.view.drawn_notes.is_empty(), "dismissed, and stays so");

    let changed = [note("devbox", "Not connected", "no route to host")];
    for _ in 0..4 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &changed);
    }
    assert_eq!(pane.view.drawn_notes.len(), 1);
}

#[test]
fn a_swipe_dismisses_a_notice_and_a_short_one_springs_back() {
    let list = Agents::new(vec![agent(1, None)]);
    let down = [note("devbox", "Not connected", "trying again")];
    let swipe = |share: f32| {
        let ctx = context(false);
        let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
        for _ in 0..4 {
            frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
        }
        let card = pane.view.drawn_notes[0].1;
        let start = Pos2::new(card.left() + 30.0, card.center().y);
        let path: Vec<Pos2> = (0..=8).map(|i| start + Vec2::new(card.width() * share * i as f32 / 8.0, 0.0)).collect();
        pointer_path(&ctx, &mut pane, &list, &mut time, &down, &path);
        (pane, card)
    };
    let (long, _) = swipe(0.4);
    assert!(long.view.drawn_notes.is_empty(), "swiped away");
    let (short, card) = swipe(0.1);
    assert_eq!(short.view.drawn_notes.len(), 1, "a short swipe leaves it");
    assert!((short.view.drawn_notes[0].1.left() - card.left()).abs() < 0.5, "back at rest");
    assert!(short.requests.is_empty());
}

/// A drag up or down that starts on a notice is the list's: the notice doesn't move, stays,
/// and the swipe doesn't hold the list's scrolling.
#[test]
fn a_drag_mostly_up_or_down_on_a_notice_is_no_swipe() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None)]);
    let down = [note("devbox", "Not connected", "trying again")];
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    for _ in 0..4 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let card = pane.view.drawn_notes[0].1;
    let start = Pos2::new(card.left() + 30.0, card.top() + 8.0);
    let button = |at, pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(start)], &none, &down);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(start, true)], &none, &down);
    // Down 60 and across 40 (more than the slop sideways, but less than down).
    for i in 1..=6 {
        let at = start + Vec2::new(i as f32 * 40.0 / 6.0, i as f32 * 10.0);
        frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(at)], &none, &down);
        assert!((pane.view.drawn_notes[0].1.left() - card.left()).abs() < 0.5, "the notice stays put");
        assert!(pane.view.swipe.as_ref().is_none_or(|s| s.sideways != Some(true)));
    }
    let end = start + Vec2::new(40.0, 60.0);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(end, false)], &none, &down);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    assert_eq!(pane.view.drawn_notes.len(), 1, "not dismissed");
    assert!(pane.view.swipe.is_none());
}

/// A swipe let go while its notice is fading (it takes no input then) still ends, so it
/// doesn't keep the list from scrolling.
#[test]
fn a_swipe_let_go_while_its_notice_fades_ends() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None)]);
    let down = [note("devbox", "Not connected", "trying again")];
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    for _ in 0..10 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let card = pane.view.drawn_notes[0].1;
    let start = Pos2::new(card.left() + 30.0, card.center().y);
    let button = |at, pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(start)], &none, &down);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(start, true)], &none, &down);
    let mid = start + Vec2::new(40.0, 0.0);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(mid)], &none, &down);
    assert!(pane.view.swipe.as_ref().is_some_and(|s| s.sideways == Some(true)), "swiping");
    // The host comes back mid-swipe: the notice fades, and the finger lifts.
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(mid, false)], &none, &[]);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &[]);
    assert!(pane.view.swipe.is_none());
}

/// A notice swiped away that comes back saying something else (while still fading) is drawn
/// at rest, not left where the swipe took it.
#[test]
fn a_swiped_notice_back_with_new_text_comes_to_rest() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None)]);
    let down = [note("devbox", "Not connected", "trying again")];
    let (mut pane, mut time, none) = (AgentsPane::new(), 0.0, Viewing::default());
    for _ in 0..10 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &down);
    }
    let card = pane.view.drawn_notes[0].1;
    let start = Pos2::new(card.left() + 30.0, card.center().y);
    let path: Vec<Pos2> = (0..=8).map(|i| start + Vec2::new(card.width() * 0.5 * i as f32 / 8.0, 0.0)).collect();
    let button = |at, pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
    frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(path[0])], &none, &down);
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(path[0], true)], &none, &down);
    for &at in &path[1..] {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![egui::Event::PointerMoved(at)], &none, &down);
    }
    frame_with(&ctx, &mut pane, &list, &mut time, vec![button(path[8], false)], &none, &down);
    assert!(pane.view.flung.contains_key("devbox"), "swiped away");
    // Mid-fade it says something new: back, and back at rest.
    let changed = [note("devbox", "Password needed", "devbox \u{00b7} enter it in a terminal")];
    for _ in 0..20 {
        frame_with(&ctx, &mut pane, &list, &mut time, vec![], &none, &changed);
    }
    assert!(!pane.view.flung.contains_key("devbox"));
    assert_eq!(pane.view.drawn_notes.len(), 1);
    assert!((pane.view.drawn_notes[0].1.left() - card.left()).abs() < 0.5, "{:?} vs {card:?}", pane.view.drawn_notes[0].1);
}

#[test]
fn notices_fit_at_every_width() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None)]);
    let notes = [
        note("devbox", "Update waiting", "devbox switches over when its agents finish, which may take a while yet"),
        note("buildbox", "Not connected", "buildbox \u{00b7} trying again"),
    ];
    for width in [200.0, 240.0, 320.0, 480.0, 800.0, 1200.0] {
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        for _ in 0..3 {
            frame_wide_with(&ctx, &mut pane, &list, &mut time, width, &notes);
        }
        let drawn = &pane.view.drawn_notes;
        assert_eq!(drawn.len(), 2, "{width}");
        let pane_rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(width, 600.0));
        for (_, card, close) in drawn {
            assert!(pane_rect.contains_rect(*card), "{width}: {card:?}");
            assert!(pane_rect.contains_rect(*close) && card.contains_rect(*close), "{width}: {close:?} in {card:?}");
        }
        assert!(row_rect(&pane, 1).top() >= drawn.last().unwrap().1.bottom(), "{width}");
    }
}

#[test]
fn the_keys_go_through_pipelines_then_needs_you_working_done_and_idle() {
    let ctx = context(false);
    let agents = Agents::new(vec![
        with_status(agent(14, None), Status::Done),
        agent(13, None),
        with_status(agent(12, None), Status::Working),
        with_status(agent(11, None), Status::NeedsYou),
        pipeline(20, Status::Working),
    ]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    let mut seen = vec![num(pane.selected.unwrap())];
    for _ in 0..4 {
        assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
        seen.push(num(pane.selected.unwrap()));
    }
    assert_eq!(seen, [20, 11, 12, 14, 13], "Idle last");
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 13, "nothing after the last");
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20);
    assert!(pane.key(egui::Key::ArrowUp, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 20, "nothing before the first");
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    assert_eq!(num(pane.selected.unwrap()), 13);
}

#[test]
fn a_closed_teams_members_arent_stops_and_an_open_teams_are() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert_eq!(stops(&pane), [1, 9]);
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert_eq!(stops(&pane), [1, 2, 3, 9]);
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(pane.selected, Some(key(2)));
}

#[test]
fn space_opens_and_closes_a_team_and_closing_moves_a_members_selection_to_the_top_row() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.expanded.contains(&key(1)) && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 2, 3, 9]);

    pane.selected = Some(key(3));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    assert!(pane.expanded.is_empty());
    assert_eq!(pane.selected, Some(key(1)), "the member's selection went up to its team's top row");
    assert_eq!(stops(&pane), [1, 9]);
    // Space on a row with no team jumps to it.
    pane.selected = Some(key(9));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(9))]);
}

#[test]
fn space_on_a_sub_agents_row_jumps_to_its_tab_and_leaves_the_team_open() {
    use crate::agents::model::sub_key;
    let ctx = context(false);
    let (first, second) = (sub_key(key(1), "s1"), sub_key(key(1), "s2"));
    let subs = [(first, "Explore", 10), (second, "Plan", 20)].map(|(k, kind, started)| Agent { pane: k, ..sub(2, Some(kind), started) });
    let agents = Agents::new(vec![agent(1, None), subs[0].clone(), subs[1].clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    settle(&ctx, &mut pane, &agents, &mut time);
    assert_eq!(pane.targets.len(), 3);
    pane.selected = Some(first);
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(first)]);
    assert!(pane.expanded.contains(&key(1)));
    // Clicking its row asks for it too.
    pane.requests.clear();
    let at = pane.targets.iter().find(|(t, _)| *t == Target::Row(second)).unwrap().1.left_top() + Vec2::new(120.0, 15.0);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![Request::Focus(second)]);
}

#[test]
fn enter_on_a_row_asks_to_focus_it() {
    let ctx = context(true);
    let agents = Agents::new((1..=3).map(|k| agent(k, None)).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    pane.selected = Some(key(2));
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Focus(key(2))]);
}

#[test]
fn clicking_a_row_jumps_and_clicking_its_chevron_toggles_without_jumping() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    let at = on_row(&pane, 9);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert_eq!(pane.requests, vec![Request::Focus(key(9))]);
    assert!(pane.view.jumped && pane.highlighted().is_none(), "the highlight is put away until a key moves it");
    pane.requests.clear();

    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.requests.is_empty(), "the chevron isn't the row");
    assert!(pane.expanded.contains(&key(1)));
    assert_eq!(pane.selected, Some(key(1)));
    assert_eq!(stops(&pane), [1, 2, 9]);
    let at = chevron(&pane, 1);
    click(&ctx, &mut pane, &agents, &mut time, at);
    assert!(pane.expanded.is_empty() && pane.requests.is_empty());
    assert_eq!(stops(&pane), [1, 9]);
}

#[test]
fn a_member_coming_on_screen_opens_its_team_and_closing_it_keeps_it_closed_while_looking() {
    let ctx = context(false);
    let agents = Agents::new(vec![agent(1, None), helper(2, "build", None, 2)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &mut time);
    assert!(pane.expanded.is_empty());
    let on = Viewing { panes: vec![2], primary: Some(2), pinned: vec![] };
    frame_viewing(&ctx, &mut pane, &agents, &mut time, vec![], &on);
    assert!(pane.expanded.contains(&key(1)), "its row is there to see");
    assert_eq!(stops(&pane), [1, 2]);
    pane.toggle_team(key(1));
    for _ in 0..3 {
        frame_viewing(&ctx, &mut pane, &agents, &mut time, vec![], &on);
    }
    assert!(pane.expanded.is_empty(), "still looking: it stays closed");
}

#[test]
fn rows_glide_when_the_list_changes_and_snap_with_animations_off() {
    for animate in [true, false] {
        let ctx = context(animate);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        let list = Agents::new(vec![agent(1, None), agent(2, None)]);
        settle(&ctx, &mut pane, &list, &mut time);
        let was = drawn_y(&pane, time, 2);
        // 2 needs you now: it moves up into its own section, over 1.
        let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::NeedsYou)]);
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
        let to = pane.view.motion.rows.get(&key(2)).unwrap().target_y();
        assert!(to < was);
        if animate {
            frame(&ctx, &mut pane, &list, &mut time, vec![]);
            let mid = drawn_y(&pane, time, 2);
            assert!(mid < was && mid > to, "gliding: {to} < {mid} < {was}");
            assert!(pane.view.motion.busy(time));
            settle(&ctx, &mut pane, &list, &mut time);
        }
        assert_eq!(drawn_y(&pane, time, 2), to);
        assert!(!pane.view.motion.busy(time));
    }
}

#[test]
fn a_gone_row_fades_out_where_it_was_and_a_new_one_fades_in() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let at = drawn_y(&pane, time, 2);
    let list = Agents::new(vec![agent(1, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let it = pane.view.motion.rows.get(&key(2)).expect("still drawn");
    assert!(it.leaving && it.opacity(time) < 1.0 && it.opacity(time) > 0.0, "{}", it.opacity(time));
    assert_eq!(it.y(time), at, "where it was");
    assert_eq!(stops(&pane), [1], "and no stop");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none(), "gone once faded");

    let list = Agents::new(vec![agent(1, None), agent(3, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let fresh = pane.view.motion.rows.get(&key(3)).unwrap();
    assert!(fresh.opacity(time) < 1.0, "fading in");
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.rows.get(&key(3)).unwrap().opacity(time), 1.0);
}

#[test]
fn the_last_row_going_leaves_the_empty_state_once_it_has_faded() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &Agents::new(vec![agent(1, None)]), &mut time);
    let none = Agents::new(vec![]);
    frame(&ctx, &mut pane, &none, &mut time, vec![]);
    assert!(!pane.view.motion.rows.is_empty(), "fading");
    settle(&ctx, &mut pane, &none, &mut time);
    assert!(pane.view.motion.rows.is_empty());
}

#[test]
fn opening_a_team_slides_its_members_out_from_under_its_top_row_and_closing_slides_them_back() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let top = drawn_y(&pane, time, 1);
    let below = drawn_y(&pane, time, 9);
    pane.toggle_team(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let member = pane.view.motion.rows.get(&key(2)).unwrap();
    assert_eq!((member.y(time - 0.05), member.opacity(time - 0.05)), (top, 0.0), "starts under the top row, unseen");
    assert!(pane.view.motion.teams.get(time, &key(1)) < 1.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(
        drawn_y(&pane, time, 9) > below && drawn_y(&pane, time, 9) < pane.view.motion.rows.get(&key(9)).unwrap().target_y(),
        "the rows below glide down"
    );
    settle(&ctx, &mut pane, &list, &mut time);
    assert_eq!(pane.view.motion.teams.get(time, &key(1)), 1.0, "the chevron has turned");

    pane.toggle_team(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let member = pane.view.motion.rows.get(&key(2)).unwrap();
    assert!(member.leaving && member.target_y() == top, "slides back under the top row");
    settle(&ctx, &mut pane, &list, &mut time);
    assert!(pane.view.motion.rows.get(&key(2)).is_none());
    assert_eq!(drawn_y(&pane, time, 9), below);
}

#[test]
fn a_pipeline_whose_stage_changes_state_stays_where_it_was() {
    let ctx = context(true);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let stage = |status| {
        let mut s = with_status(helper(2, "build", Some("build"), 5), status);
        s.team.parent = Some(key(1));
        s
    };
    let mut older = pipeline(3, Status::Working);
    older.team.started = 1;
    let mut newer = pipeline(1, Status::Working);
    newer.team.started = 9;
    let list = Agents::new(vec![older.clone(), newer.clone(), stage(Status::Working), agent(7, None)]);
    settle(&ctx, &mut pane, &list, &mut time);
    let before: Vec<f32> = [1, 3, 7].iter().map(|k| drawn_y(&pane, time, *k)).collect();
    // The stage needs you: the pipeline is Needs you, and still in Pipelines.
    let list = Agents::new(vec![older, newer, stage(Status::NeedsYou), agent(7, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert!(!pane.view.motion.busy(time), "nothing moves");
    let after: Vec<f32> = [1, 3, 7].iter().map(|k| drawn_y(&pane, time, *k)).collect();
    assert_eq!(before, after);
    assert_eq!(stops(&pane), [1, 3, 7]);
}

#[test]
fn the_rows_arent_made_again_while_the_generation_is_the_same() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let rows = Arc::clone(pane.view.rows.as_ref().unwrap());
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
    // A new list, even of the same agents, is new rows.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame(&ctx, &mut pane, &again, &mut time, vec![]);
    assert!(!Arc::ptr_eq(&rows, pane.view.rows.as_ref().unwrap()));
}

#[test]
fn the_layout_is_kept_until_the_rows_the_width_or_an_open_team_change() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let first = laid(&pane);
    for _ in 0..3 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    assert!(Arc::ptr_eq(&first, &laid(&pane)), "nothing changed: the same layout");

    // A team opens: laid out again, with its rows.
    pane.expanded.insert(key(1));
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    let open = laid(&pane);
    assert!(!Arc::ptr_eq(&first, &open));
    assert!(Arc::ptr_eq(&open.rows, &first.rows), "the rows themselves are kept");
    assert_eq!(stops(&pane), [1, 2, 3]);

    // A narrower pane: laid out again.
    frame_wide(&ctx, &mut pane, &list, &mut time, 400.0);
    let narrow = laid(&pane);
    assert!(!Arc::ptr_eq(&open, &narrow) && narrow.width == 400.0);
    assert!(narrow.layout.metrics.narrow);

    // A new list (even of the same agents): new rows, laid out again.
    let again = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(3, None)]);
    frame_wide(&ctx, &mut pane, &again, &mut time, 400.0);
    let relisted = laid(&pane);
    assert!(!Arc::ptr_eq(&relisted.rows, &narrow.rows));
}

#[test]
fn narrow_and_wide_each_agent_is_a_card() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), with_status(agent(2, None), Status::Working)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for width in [400.0, 800.0] {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        assert_eq!(laid(&pane).layout.cards.len(), 2, "{width}");
        assert_eq!(stops(&pane), [2, 1]);
    }
}

/// Enough agents that their rows overflow [`frame`]'s window, and a pane that has drawn
/// them once.
fn overflowing(ctx: &egui::Context, time: &mut f64) -> (Agents, AgentsPane) {
    let agents = Agents::new((1..40).map(|p| agent(p, None)).collect());
    let mut pane = AgentsPane::new();
    frame(ctx, &mut pane, &agents, time, vec![]);
    (agents, pane)
}

#[test]
fn the_wheel_scrolls_the_rows_and_shows_the_scrollbar() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (agents, mut pane) = overflowing(&ctx, &mut time);
    let wheel = |modifiers| {
        vec![
            egui::Event::PointerMoved(Pos2::new(400.0, 300.0)),
            egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -200.0), modifiers },
        ]
    };
    let before = time;
    frame(&ctx, &mut pane, &agents, &mut time, wheel(Default::default()));
    for _ in 0..20 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert!(pane.scroll.pos > 0.0);
    assert_eq!(pane.scroll.pos, pane.scroll.target);
    assert!(pane.scroll.active_at > before, "the scrollbar shows");

    let at = pane.scroll.pos;
    frame(&ctx, &mut pane, &agents, &mut time, wheel(egui::Modifiers::COMMAND));
    for _ in 0..20 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!(pane.scroll.pos, at, "Ctrl / Cmd+wheel zooms, it doesn't scroll");
}

#[test]
fn scrolling_keeps_a_selection_moved_to_by_key_in_view() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (agents, mut pane) = overflowing(&ctx, &mut time);
    assert!(pane.key(egui::Key::End, egui::Modifiers::NONE));
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    let selected = pane.highlighted().unwrap();
    assert!(pane.scroll.pos > 0.0);
    let r = row_rect(&pane, num(selected));
    assert!(r.top() >= 0.0 && r.bottom() <= 600.0, "{r:?}");
    // And back to the first: its section header comes along.
    assert!(pane.key(egui::Key::Home, egui::Modifiers::NONE));
    for _ in 0..30 {
        frame(&ctx, &mut pane, &agents, &mut time, vec![]);
    }
    assert_eq!(pane.scroll.pos, 0.0);
}

#[test]
fn keys_with_ctrl_or_alt_are_not_navigation() {
    let ctx = reveal_ctx();
    let mut time = 0.0;
    let (_, mut pane) = overflowing(&ctx, &mut time);
    let at = pane.selected;
    assert!(!pane.key(egui::Key::J, egui::Modifiers::CTRL));
    assert!(!pane.key(egui::Key::ArrowDown, egui::Modifiers::ALT));
    assert_eq!(pane.selected, at);
    assert!(pane.key(egui::Key::J, egui::Modifiers::SHIFT));
    let by_j = pane.selected;
    assert_ne!(by_j, at);
    pane.selected = at;
    assert!(pane.key(egui::Key::ArrowDown, egui::Modifiers::NONE));
    assert_eq!(pane.selected, by_j, "Shift+J moves like ArrowDown");
}

#[test]
fn a_selection_that_is_gone_moves_to_its_teams_top_row_or_the_first_row() {
    let ctx = context(false);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), agent(9, None)]);
    pane.expanded.insert(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    pane.selected = Some(key(2));
    // The helper is gone: the team broke up, so there's no top row to go to.
    let list = Agents::new(vec![agent(1, None), agent(9, None)]);
    frame(&ctx, &mut pane, &list, &mut time, vec![]);
    assert_eq!(pane.selected, Some(key(1)), "the first row");
    assert!(pane.expanded.is_empty(), "no longer a team: it closes");
}

/// A card's border, hovered or not, is drawn whole: inside its rect, which is inside the
/// list's clip, so the first card's rounded corners aren't cut by the pane's top.
#[test]
fn a_cards_border_is_never_cut_by_the_lists_edge() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let first = laid(&pane).layout.cards[0].1;
    // Hover the first card.
    let at = first.left_top() + Vec2::new(60.0, 10.0);
    let input = |time: f64| egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 600.0))),
        time: Some(time),
        events: vec![egui::Event::PointerMoved(at)],
        ..Default::default()
    };
    let theme = Theme::from_config(&crate::config::Config::default());
    let viewing = Viewing::default();
    let mut shapes = Vec::new();
    for _ in 0..3 {
        time += 0.2;
        shapes = ctx
            .run(input(time), |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let rect = ui.max_rect();
                    pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused: true, c: &theme, agents: &list, notes: &[], viewing: &viewing });
                });
            })
            .shapes;
    }
    let borders: Vec<_> = shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius.nw == crate::agents::view::paint::CARD_RADIUS => Some((r, s.clip_rect)),
            _ => None,
        })
        .collect();
    assert_eq!(borders.len(), 2, "a border per card");
    for (r, clip) in borders {
        assert_eq!(r.stroke_kind, egui::StrokeKind::Inside);
        assert!(clip.contains_rect(r.rect), "{:?} cut by {clip:?}", r.rect);
    }
}

/// The top of each section header's title as drawn, top to bottom (its glyph is level with
/// it, but each glyph's bounds differ).
fn header_ink_tops(shapes: &[egui::epaint::ClippedShape], pane: &AgentsPane) -> Vec<f32> {
    let l = laid(pane);
    let texts = texts_at(shapes);
    l.layout
        .headers
        .iter()
        .map(|(section, _)| texts.iter().filter(|(t, _)| t == section.title()).map(|(_, r)| r.top()).fold(f32::INFINITY, f32::min))
        .collect()
}

/// With no notices, the first section header sits right under the pane's bar: its ink as far
/// below the body's top as a later header's is below the card above it (the gap between
/// sections), at every pane width and on a phone. Before, two 6 pt pads came on top of it.
#[test]
fn the_first_section_header_sits_a_section_gap_below_the_top() {
    let ctx = context(false);
    let list = Agents::new(vec![with_status(agent(1, None), Status::NeedsYou), agent(2, None), agent(3, None)]);
    for width in [200.0, 320.0, 390.0, 519.0, 600.0, 800.0, 1200.0] {
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let inks = header_ink_tops(&shapes, &pane);
        assert_eq!(inks.len(), 2, "{width}: two sections");
        // With no notices and at scroll 0, content coordinates are the screen's.
        assert_eq!((pane.view.inset, pane.scroll.pos), (0.0, 0.0));
        let l = laid(&pane);
        let above = l.layout.cards.iter().map(|(_, c)| c.bottom()).filter(|b| *b <= inks[1]).fold(f32::NEG_INFINITY, f32::max);
        let section_gap = inks[1] - above;
        assert!(section_gap > 4.0 && section_gap < 20.0, "{width}: a small gap between sections: {section_gap}");
        // The body's top is the pane's (the screen's) top here.
        let top_gap = inks[0];
        assert!(top_gap <= section_gap + 0.5 && top_gap >= section_gap - 1.0, "{width}: {top_gap} below the top, {section_gap} between sections");
    }
}

/// With a notice showing, the first section header and the first card at scroll 0 sit fully
/// below it, at every width; once it's dismissed and gone, the list is back at the top.
#[test]
fn the_list_starts_below_a_notice_at_every_width() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None)]);
    let notes = [note("devbox", "Not connected", "devbox \u{00b7} trying again in a while, it has been down for some time")];
    for width in [200.0, 360.0, 800.0, 1200.0] {
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let bare = header_ink_tops(&frame_wide(&ctx, &mut pane, &list, &mut time, width), &pane)[0];
        frame_wide_with(&ctx, &mut pane, &list, &mut time, width, &notes);
        let shapes = frame_wide_with(&ctx, &mut pane, &list, &mut time, width, &notes);
        let notice = pane.view.drawn_notes[0].1;
        let first = card_rects(&shapes)
            .into_iter()
            .filter(|c| c.top() > notice.top())
            .fold(None, |a: Option<Rect>, c| Some(a.map_or(c, |a| if c.top() < a.top() { c } else { a })));
        let first = first.expect("a card");
        assert!(first.top() >= notice.bottom(), "{width}: {first:?} under {notice:?}");
        assert!(row_rect(&pane, 1).top() >= notice.bottom() || row_rect(&pane, 2).top() >= notice.bottom());
        let ink = header_ink_tops(&shapes, &pane)[0];
        assert!(ink >= notice.bottom(), "{width}: the header's {ink} under {notice:?}");
        assert!(ink - notice.bottom() <= bare + 0.5, "{width}: no more room under the notice than at the top");
    }
}

/// Every shape drawn once the pane has settled with `viewing` on screen (`focused` or not).
fn viewing_shapes(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, time: &mut f64, viewing: &Viewing, focused: bool) -> Vec<egui::Shape> {
    let theme = Theme::from_config(&crate::config::Config::default());
    let mut shapes = Vec::new();
    for _ in 0..12 {
        *time += 0.05;
        let input =
            egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 600.0))), time: Some(*time), ..Default::default() };
        shapes = ctx
            .run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let rect = ui.max_rect();
                    pane.paint(ui, ui.painter(), rect, PaintArgs { pane: 1, focused, c: &theme, agents, notes: &[], viewing });
                });
            })
            .shapes;
    }
    fn walk(s: egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.into_iter().for_each(|s| walk(s, out)),
            s => out.push(s),
        }
    }
    let mut out = Vec::new();
    shapes.into_iter().for_each(|s| walk(s.shape, &mut out));
    out
}

/// Whether `c` is the accent, at any strength.
fn is_accent(c: Color32) -> bool {
    let a = c.a() as f32;
    if a < 4.0 {
        return false;
    }
    let accent = crate::ui::theme::ACCENT;
    let un = |v: u8| v as f32 * 255.0 / a;
    (un(c.r()) - accent.r() as f32).abs() < 14.0 && (un(c.g()) - accent.g() as f32).abs() < 14.0 && (un(c.b()) - accent.b() as f32).abs() < 14.0
}

/// The glass the pane drew last frame, by row: how strong.
fn glass_of(pane: &AgentsPane) -> HashMap<AgentKey, f32> {
    pane.view.drawn_glass.iter().map(|(k, _, s)| (*k, *s)).collect()
}

/// In any state (selected, on screen in the focused pane or another, pinned, a member on
/// screen, the pane focused or not), nothing on a card or a member's row is drawn in the
/// accent but its glass: no ring, border, fill or glow.
#[test]
fn no_card_or_row_has_an_accent_stroke_or_fill_but_its_glass() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), helper(4, "build", None, 4), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    pane.selected = Some(key(3));
    for (viewing, focused) in [
        (Viewing::default(), true),
        (Viewing { panes: vec![1, 2, 4], primary: Some(1), pinned: vec![2] }, true),
        (Viewing { panes: vec![1, 3, 4], primary: Some(4), pinned: vec![] }, false),
    ] {
        let shapes = viewing_shapes(&ctx, &mut pane, &list, &mut time, &viewing, focused);
        let glass: Vec<Rect> = pane.view.drawn_glass.iter().map(|(_, r, _)| *r).collect();
        for s in &shapes {
            match s {
                egui::Shape::Rect(r) => {
                    assert!(!(r.stroke.width > 0.0 && is_accent(r.stroke.color)), "an accent stroke: {r:?}");
                    if is_accent(r.fill) {
                        assert!(glass.iter().any(|g| close(*g, r.rect)), "an accent fill that isn't glass: {r:?} (glass {glass:?})");
                    }
                }
                egui::Shape::Circle(c) => assert!(!is_accent(c.fill) && !is_accent(c.stroke.color), "{c:?}"),
                egui::Shape::Path(p) => {
                    assert!(!is_accent(p.fill) && !matches!(p.stroke.color, egui::epaint::ColorMode::Solid(c) if is_accent(c)), "{p:?}")
                }
                _ => {}
            }
        }
    }
}

/// The agent in the focused pane has full glass at rest, even with the selection elsewhere
/// and with nothing selected (jumped from the Agents tab); an agent on screen in another pane
/// has fainter glass; one not on screen, none.
#[test]
fn the_focused_panes_agent_has_glass_at_rest_and_another_panes_fainter_glass() {
    use crate::agents::view::paint::{GLASS_FAINT, GLASS_FULL};
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None), agent(5, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let on = Viewing { panes: vec![1, 2], primary: Some(1), pinned: vec![] };
    pane.selected = Some(key(3));
    viewing_shapes(&ctx, &mut pane, &list, &mut time, &on, true);
    let g = glass_of(&pane);
    assert_eq!(g.get(&key(3)), Some(&GLASS_FULL), "the selection: {g:?}");
    assert_eq!(g.get(&key(1)), Some(&GLASS_FULL), "the focused pane's agent: {g:?}");
    assert!((g[&key(2)] - GLASS_FAINT).abs() < 0.01, "another pane's, fainter: {g:?}");
    assert!(!g.contains_key(&key(5)), "{g:?}");
    // Nothing selected (jumped from): the gliding glass is on the focused pane's agent.
    pane.view.jumped = true;
    viewing_shapes(&ctx, &mut pane, &list, &mut time, &on, true);
    let g = glass_of(&pane);
    assert_eq!(g.get(&key(1)), Some(&GLASS_FULL), "{g:?}");
    assert!(!g.contains_key(&key(3)), "the jumped-from card isn't left highlighted: {g:?}");
    assert_eq!(g.len(), 2, "{g:?}");
}

/// Every text a frame drew, whether it was cut short (with an ellipsis), and whether it's in
/// the bold font (a card's first line).
fn drawn_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, bool, bool)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, bool, bool)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let bold = t
                    .galley
                    .job
                    .sections
                    .first()
                    .is_some_and(|s| s.format.font_id.family == egui::FontFamily::Name(crate::ui::paint::UI_BOLD.into()));
                out.push((t.galley.text().to_string(), t.galley.elided, bold));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// An agent `status`, asleep or not, with a long name and no task, in a pane of the usual
/// width: its card shows its whole name on its first line, as one at work does, with no
/// ellipsis (it showed its folder there, its name only on the line under it).
fn shows_its_whole_name(status: Status, asleep: bool) {
    let name = "Rework the tracker so remote panes follow their transcripts";
    let mut a = Agent { name: name.into(), task: None, session: Some(name.into()), status, ..agent(1, None) };
    if asleep {
        a.source = Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane: None,
            asleep: true,
        };
    }
    let ctx = context(false);
    let list = Agents::new(vec![a]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    let texts = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(texts.iter().any(|(t, cut, bold)| t == name && !cut && *bold), "its name, whole, on its first line: {texts:?}");
    assert!(!texts.iter().any(|(_, cut, _)| *cut), "nothing cut short: {texts:?}");
    // Too narrow for it: cut short with an ellipsis, not faded out.
    frame_wide(&ctx, &mut pane, &list, &mut time, 300.0);
    let narrow = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, 300.0));
    assert!(narrow.iter().any(|(t, cut, bold)| t == name && *cut && *bold), "{narrow:?}");
}

#[test]
fn a_sleeping_agents_card_shows_its_whole_name() {
    shows_its_whole_name(Status::Idle, true);
}

#[test]
fn an_idle_agents_card_shows_its_whole_name() {
    shows_its_whole_name(Status::Idle, false);
}

/// The full-strength glass drawn in a frame: each rect filled with its flat fill (glass
/// where it can't draw, as here with no GPU).
pub(super) fn selection_fills(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r)
                if r.fill == crate::agents::view::paint::glass_fill(crate::ui::theme::ACCENT, crate::agents::view::paint::GLASS_FULL) =>
            {
                out.push(r.rect)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

pub(super) fn close(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 0.5 && (a.max - b.max).length() < 0.5
}

/// Only the selected card is glass: one piece, over its whole card, none on the others; and
/// none when the selection was jumped from (a card jumped to isn't left highlighted).
#[test]
fn only_the_selected_card_gets_glass() {
    let ctx = context(false);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    pane.selected = Some(key(2));
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert_eq!(fills.len(), 1, "{fills:?}");
    assert!(close(fills[0], row_rect(&pane, 2)), "over card 2: {fills:?} vs {:?}", row_rect(&pane, 2));
    pane.view.jumped = true;
    assert!(selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0)).is_empty());
}

/// When the selection moves, the glass heads for the newly selected card and glides there,
/// not jumping: a frame after, it's on its way, between the two.
#[test]
fn the_glass_follows_the_selection() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.selected = Some(key(1));
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    let (first, last) = (row_rect(&pane, 1), row_rect(&pane, 3));
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && close(fills[0], first), "{fills:?}");
    pane.selected = Some(key(3));
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    let heading = pane.glass_heading().expect("glass");
    assert!((heading.top() - (last.top() + pane.scroll.pos)).abs() < 0.5, "heading for card 3: {heading:?} vs {last:?}");
    assert!(fills.len() == 1 && close(fills[0], first), "it sets off from card 1: {fills:?}");
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && fills[0].top() > first.top() && fills[0].top() < last.top(), "gliding: {fills:?}");
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    let fills = selection_fills(&frame_wide(&ctx, &mut pane, &list, &mut time, 760.0));
    assert!(fills.len() == 1 && close(fills[0], last), "there: {fills:?}");
}

/// A sleeping agent's card says its whole title, as `nex-host ls` does (its name and its
/// role): on one line where it fits, run on into the next where it doesn't, never cut short
/// at a pane's usual widths.
#[test]
fn a_sleeping_agents_card_shows_its_whole_title() {
    let title = "Agents pane redesign (build)";
    let mut a = Agent { name: "Agents pane redesign".into(), task: None, session: Some("Agents pane redesign".into()), ..agent(1, None) };
    a.team.role = Some("build".into());
    a.source = Source::Remote {
        host: "devbox".into(),
        target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
        session: "s".into(),
        pane: None,
        asleep: true,
    };
    let ctx = context(false);
    let list = Agents::new(vec![a.clone()]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    for width in [760.0, 420.0] {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let texts = drawn_texts(&frame_wide(&ctx, &mut pane, &list, &mut time, width));
        assert!(texts.iter().any(|(t, cut, bold)| t == title && !cut && *bold), "{width}: {texts:?}");
    }
    // Too long for its line: on two, whole. Where it needs about one and a half lines depends
    // on the system's sans, so it's measured: at every width where the title is clearly more
    // than one line's room and clearly less than two, it's drawn on two lines, nothing cut.
    let long = "Rework the tracker so remote panes follow their transcripts (build)";
    let mut b = Agent { name: long.trim_end_matches(" (build)").into(), ..a };
    b.session = Some(b.name.clone());
    let list = Agents::new(vec![b]);
    /// The title's galley: its rows, whether cut, its line's room and its font.
    fn find(s: &egui::Shape, long: &str, out: &mut Option<(usize, bool, f32, egui::FontId)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| find(s, long, out)),
            egui::Shape::Text(t) if t.galley.text() == long => {
                let font = t.galley.job.sections[0].format.font_id.clone();
                *out = Some((t.galley.rows.len(), t.galley.elided, t.galley.job.wrap.max_width, font));
            }
            _ => {}
        }
    }
    let mut checked = 0;
    for width in (300..=900).step_by(20).map(|w| w as f32) {
        frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let mut got = None;
        shapes.iter().for_each(|s| find(&s.shape, long, &mut got));
        let (rows, cut, room, font) = got.unwrap_or_else(|| panic!("{width}: the title isn't drawn"));
        let one_line = ctx.fonts_mut(|f| f.layout_no_wrap(long.into(), font, Color32::WHITE)).size().x;
        if one_line > room * 1.15 && one_line < room * 1.7 {
            assert_eq!((rows, cut), (2, false), "{width}: two lines, nothing cut ({one_line} pt in {room} pt lines)");
            checked += 1;
        }
    }
    assert!(checked > 0, "no width needed one and a half lines");
}

/// Each card's rect as drawn: the rects stroked with a card's corners.
fn card_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.corner_radius == egui::CornerRadius::same(crate::agents::view::paint::CARD_RADIUS) => {
                out.push(r.rect)
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

/// While a selected team opens or closes, its glass is its card as drawn, frame by frame:
/// they grow and shrink as one, not the glass easing after the card.
#[test]
fn the_glass_opens_and_closes_with_its_card() {
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "review", None, 3), agent(9, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.selected = Some(key(1));
    for _ in 0..24 {
        frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
    }
    for _ in 0..2 {
        pane.toggle_team(key(1));
        let mut heights = Vec::new();
        for _ in 0..12 {
            let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 760.0);
            let glass = selection_fills(&shapes);
            assert_eq!(glass.len(), 1);
            let card = card_rects(&shapes).into_iter().find(|c| (c.top() - glass[0].top()).abs() < 0.5).expect("its card");
            assert!(close(glass[0], card), "glass {:?} vs card {card:?}", glass[0]);
            heights.push(card.height());
        }
        assert!(heights.windows(2).any(|w| w[0] != w[1]), "it moved: {heights:?}");
    }
}

/// The tile of a run nested under the agent that started it moves while a stage works,
/// drawn by the whole pane (its badge from the run, its phase from the clock).
#[test]
fn a_nested_runs_tile_moves_in_the_pane_while_its_stage_works() {
    let ctx = context(true);
    let mut run = pipeline(2, Status::Idle);
    run.team.parent = Some(key(1));
    let mut stage = with_status(agent(5, None), Status::Working);
    stage.team.parent = Some(key(2));
    let list = Agents::new(vec![agent(1, None), run, stage]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let tile = |pane: &AgentsPane| {
        let l = laid(pane);
        let at = l.rows.find(key(2)).and_then(|i| l.layout.rows.iter().find(|p| p.row == i)).expect("the run is shown");
        at.avatar.translate(row_rect(pane, 2).min - at.rect.min).shrink(2.0)
    };
    let drawn = |shapes: &[egui::epaint::ClippedShape], inside: Rect| {
        fn walk(s: &egui::Shape, inside: Rect, out: &mut Vec<String>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, inside, out)),
                egui::Shape::Circle(c) if inside.contains(c.center) => out.push(format!("{c:?}")),
                _ => {}
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, inside, &mut out));
        out
    };
    let a = drawn(&frame_wide(&ctx, &mut pane, &list, &mut time, 600.0), tile(&pane));
    time += 0.7;
    let b = drawn(&frame_wide(&ctx, &mut pane, &list, &mut time, 600.0), tile(&pane));
    assert!(!a.is_empty());
    assert_ne!(a, b, "it moves");
}

/// Each section header draws its glyph, in its status's color, left of its title and level
/// with it: Pipelines, Needs you, Working, Done, Idle.
#[test]
fn each_section_header_draws_its_icon() {
    use crate::agents::view::paint::section_glyph;
    use crate::agents::view::rows::Section;
    let ctx = context(false);
    let list = Agents::new(vec![
        pipeline(20, Status::Working),
        with_status(agent(11, None), Status::NeedsYou),
        with_status(agent(12, None), Status::Working),
        with_status(agent(13, None), Status::Done),
        agent(14, None),
    ]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let mut texts: Vec<(String, Color32, Rect, f32)> = Vec::new();
    fn walk(s: &egui::Shape, out: &mut Vec<(String, Color32, Rect, f32)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let size = t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size);
                out.push((t.galley.text().to_string(), t.fallback_color, t.visual_bounding_rect(), size))
            }
            _ => {}
        }
    }
    shapes.iter().for_each(|s| walk(&s.shape, &mut texts));
    for section in [
        Section::Pipelines,
        Section::Status(Status::NeedsYou),
        Section::Status(Status::Working),
        Section::Status(Status::Done),
        Section::Status(Status::Idle),
    ] {
        let (glyph, color) = section_glyph(section);
        let icon = texts.iter().find(|(t, ..)| *t == glyph.char().to_string()).unwrap_or_else(|| panic!("{section:?}: no icon"));
        assert_eq!(icon.1, color, "{section:?}: in its color");
        let title = texts.iter().find(|(t, ..)| t == section.title()).expect("its title");
        // As large as a card's name, its icon about as tall as its capitals.
        assert_eq!(title.3, crate::agents::view::layout::Metrics::WIDE.font1, "{section:?}: a card name's size");
        let side = icon.2.width().max(icon.2.height());
        assert!(side >= title.3 * 0.75 && side <= title.3 * 1.4, "{section:?}: icon {:?} for {} pt text", icon.2, title.3);
        assert!(
            icon.2.right() <= title.2.left() && (icon.2.center().y - title.2.center().y).abs() < 3.0,
            "{section:?}: left of its title, level with it: {:?} {:?}",
            icon.2,
            title.2
        );
    }
    let glyphs: Vec<char> = [
        Section::Pipelines,
        Section::Status(Status::NeedsYou),
        Section::Status(Status::Working),
        Section::Status(Status::Done),
        Section::Status(Status::Idle),
    ]
    .iter()
    .map(|s| section_glyph(*s).0.char())
    .collect();
    assert_eq!(glyphs.iter().collect::<HashSet<_>>().len(), 5, "each its own");
}

/// A helper `nex-host spawn` started from an agent on an ssh host is drawn in its parent's
/// card, under it, with the connector between them, whatever their statuses (Done and Idle
/// too).
#[test]
fn a_remote_agents_nex_host_child_is_drawn_under_it_on_a_connector() {
    use crate::agents::model::remote_key;
    let remote = |session: &str, status: Status| {
        let mut a = with_status(agent(1, None), status);
        a.pane = remote_key("devbox", session);
        a.source = Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: session.into(),
            pane: None,
            asleep: false,
        };
        a
    };
    let (parent_key, child_key) = (remote_key("devbox", "a1b2c3d4"), remote_key("devbox", "e5f6a7b8"));
    for (parent_status, child_status) in
        [(Status::Idle, Status::Working), (Status::Done, Status::Idle), (Status::Idle, Status::Done), (Status::Idle, Status::Idle)]
    {
        let parent = remote("a1b2c3d4", parent_status);
        let mut child = remote("e5f6a7b8", child_status);
        child.team.parent = Some(parent_key);
        child.team.role = Some("demo-helper".into());
        let list = Agents::new(vec![parent, child]);
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
        pane.toggle_team(parent_key);
        frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
        let l = laid(&pane);
        let row = |k| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == k).unwrap_or_else(|| panic!("{k:?} shown"));
        let (top, under) = (row(parent_key), row(child_key));
        assert_eq!(l.rows.rows[under.row].parent, Some(top.row), "{parent_status:?}/{child_status:?}: in its card, under it");
        assert!(under.rect.top() >= top.rect.bottom() && under.level == 1);
        // Its connector: an arm to it, and the line from its parent down to it.
        let arm = l.layout.slots.iter().find(|(r, _)| r.width() > 0.0 && r.top() == under.rect.top()).expect("an arm to it").0;
        assert_eq!(arm.center().y, under.avatar.center().y);
        assert!(l.layout.slots.iter().any(|(r, _)| r.width() <= 0.0 && r.top() < under.rect.top()), "the line down to it");
        // And they're drawn: line segments left of its avatar, at its arm.
        let on_screen =
            pane.targets.iter().find(|(t, _)| *t == Target::Row(child_key)).expect("a stop").1.translate(Vec2::new(0.0, 6.0 - pane.scroll.pos));
        let off = on_screen.min - under.rect.min;
        let arm = arm.translate(off);
        let mut drawn = 0;
        fn walk(s: &egui::Shape, arm: Rect, n: &mut usize) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, arm, n)),
                egui::Shape::LineSegment { points, .. } if points.iter().any(|p| arm.expand(2.0).contains(*p)) => *n += 1,
                egui::Shape::Path(p) if p.points.iter().any(|q| arm.expand(2.0).contains(*q)) => *n += 1,
                egui::Shape::Rect(r) if r.fill == crate::agents::view::paint::BRANCH_INK && r.rect.intersects(arm.expand(2.0)) => *n += 1,
                _ => {}
            }
        }
        shapes.iter().for_each(|s| walk(&s.shape, arm, &mut drawn));
        assert!(drawn > 0, "{parent_status:?}/{child_status:?}: the connector is drawn at {arm:?}");
    }
}

/// An agent's card with a `nex-host spawn` helper and a run it started (and the run's stage):
/// the helper first, hanging off the agent's tile by a connector; then the run at the agent's
/// level with no connector to it, as on main; its stage hanging off the run's tile. The
/// connectors are in a color that shows on the card's glass.
#[test]
fn helpers_hang_off_the_agent_and_stages_off_the_run_but_the_run_has_no_connector() {
    use crate::agents::view::paint::BRANCH_INK;
    assert!(BRANCH_INK.a() >= 100, "plainly visible: {BRANCH_INK:?}");
    let mut run = pipeline(2, Status::Idle);
    run.team.parent = Some(key(1));
    run.team.started = 2;
    let mut stage = agent(3, Some(2));
    stage.session = Some("build".into());
    let mut spawned = helper(4, "demo-helper", Some("demo-helper"), 4);
    spawned.status = Status::Done;
    let list = Agents::new(vec![agent(1, None), run, stage, spawned]);
    let ctx = context(false);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.toggle_team(key(1));
    settle(&ctx, &mut pane, &list, &mut time);
    let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, 600.0);
    let l = laid(&pane);
    let placed = |n: u64| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap_or_else(|| panic!("a{n} shown"));
    let off = row_rect(&pane, 1).min - placed(1).rect.min;
    let mut inked: Vec<Rect> = Vec::new();
    fn walk(s: &egui::Shape, out: &mut Vec<Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Rect(r) if r.fill == BRANCH_INK => out.push(r.rect),
            egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(BRANCH_INK) => out.push(Rect::from_points(&p.points)),
            _ => {}
        }
    }
    shapes.iter().for_each(|s| walk(&s.shape, &mut inked));
    // The helper, then the run, then its stage.
    let order: Vec<u64> = l.layout.rows.iter().map(|p| num(l.rows.rows[p.row].key())).collect();
    assert_eq!(order, [1, 4, 2, 3]);
    // No arm to the run: it sits at the agent's level.
    let run = placed(2);
    assert_eq!(run.level, 0);
    assert!(
        !l.layout.slots.iter().any(|(r, _)| r.width() > 0.0 && (r.center().y - run.avatar.center().y).abs() < 1.0),
        "no connector to the run: {:?}",
        l.layout.slots
    );
    for (child, parent, level) in [(4, 1, 1), (3, 2, 1)] {
        let (c, p) = (placed(child), placed(parent));
        assert_eq!(c.level, level, "a{child}");
        // Its arm: from its parent's tile's column to just short of its own tile.
        let arm = l
            .layout
            .slots
            .iter()
            .find(|(r, _)| r.width() > 0.0 && (r.center().y - c.avatar.center().y).abs() < 1.0)
            .unwrap_or_else(|| panic!("a{child}: an arm"))
            .0;
        assert!((arm.left() - p.avatar.center().x).abs() < 1.5, "a{child}: from a{parent}'s tile: {arm:?} {:?}", p.avatar);
        assert!(arm.right() <= c.avatar.left() && arm.right() > c.avatar.left() - 8.0, "a{child}: up to its tile");
        // The line down to it starts under its parent's tile.
        let top = l.layout.slots.iter().filter(|(r, _)| (r.left() - arm.left()).abs() < 0.5).map(|(r, _)| r.top()).fold(f32::INFINITY, f32::min);
        assert!(top >= p.avatar.bottom() - 0.5 && top <= p.avatar.bottom() + 6.0, "a{child}: the line starts under a{parent}'s tile ({top})");
        // And it's drawn.
        let on_screen = arm.translate(off).expand(1.5);
        assert!(inked.iter().any(|r| r.intersects(on_screen)), "a{child}: drawn at {on_screen:?}");
    }
}

/// The texts drawn in `shapes`, with the rect each takes on screen (clipped to its clip).
fn texts_at(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Rect)> {
    fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect().intersect(clip);
                if r.is_positive() {
                    out.push((t.galley.text().to_string(), r))
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
    out
}

/// However narrow the pane, a card says its title, its task and its meta line, and a member's
/// row its name, task and meta line: each cut short with an ellipsis, none left out.
#[test]
fn every_line_shows_at_every_width_cut_short_not_dropped() {
    let mut lead = agent(1, None);
    lead.name = "Fix the flaky login test on the staging box".into();
    lead.task = Some("Fix the flaky login test on the staging box".into());
    lead.session = Some("login-fixer-with-a-long-name".into());
    lead.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let mut member = helper(2, "reviewer-of-the-login-fix", Some("reviewer"), 2);
    member.task = Some("Reviewing the login fix against the plan in PLAN.md".into());
    member.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let mut run = pipeline(3, Status::Working);
    run.name = "feature-pipeline-run".into();
    run.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 is on the login fix"));
    run.cwd = Some(std::path::PathBuf::from("/home/u/code/a-project-with-a-long-folder-name"));
    let list = Agents::new(vec![lead, member, run]);
    for width in [240.0, 300.0, 420.0, 700.0] {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let texts = texts_at(&shapes);
        // Each row's title, task and meta line (its kind) are all drawn.
        for (n, wants) in [
            (1, ["login-fixer-with-a-long-name", "Fix the flaky login test on the staging box", "claude"]),
            (2, ["reviewer-of-the-login-fix", "Reviewing the login fix against the plan in PLAN.md", "claude"]),
            (3, ["feature-pipeline-run", "build-2 is on the login fix", "a-project-with-a-long-folder-name"]),
        ] {
            let r = row_rect(&pane, n).intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0)));
            let found: Vec<&String> = texts.iter().filter(|(_, tr)| r.contains(tr.center())).map(|(t, _)| t).collect();
            for want in wants {
                assert!(found.iter().any(|t| t.as_str() == want), "a{n} at {width}: {want:?} missing from {found:?}");
            }
            // None runs past the row's right edge.
            for (t, tr) in texts.iter().filter(|(_, tr)| r.contains(tr.center())) {
                assert!(tr.right() <= r.right() + 0.5, "a{n} at {width}: {t:?} runs out of its row: {tr:?} in {r:?}");
            }
        }
    }
}

/// The glass on the card at `key`: (its rect, strength) for its own glass and for the
/// gliding glass (drawn last), as last drawn.
pub(super) fn glasses_on(pane: &AgentsPane, k: AgentKey) -> Vec<(Rect, f32)> {
    pane.view.drawn_glass.iter().filter(|(g, _, _)| *g == k).map(|(_, r, s)| (*r, *s)).collect()
}

/// Focus moving to another pane's agent glides the glass from the old card to the new one
/// in `GLASS_GLIDE`, through the rects between; neither card's own glass pops: the new
/// card's fades out as the glass arrives, the old card's fades in as it leaves.
#[test]
fn a_focus_change_glides_the_glass_to_the_new_card_and_hands_off_without_popping() {
    use crate::agents::view::paint::{GLASS_FAINT, GLASS_FULL};
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.view.jumped = true;
    let first = Viewing { panes: vec![1, 2], primary: Some(1), pinned: vec![] };
    for _ in 0..30 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &first);
    }
    let card = |pane: &AgentsPane, n: u64| row_rect(pane, n);
    let (from, to) = (glasses_on(&pane, key(1)).last().unwrap().0, card(&pane, 2));
    assert_eq!(from, card(&pane, 1), "on the focused pane's agent");
    let second = Viewing { panes: vec![1, 2], primary: Some(2), pinned: vec![] };
    let (mut tops, mut own_1, mut own_2) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..20 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &second);
        let on_2 = glasses_on(&pane, key(2));
        if pane.view.glass.as_ref().is_some_and(|g| g.key == key(2)) {
            tops.push(on_2.last().expect("the gliding glass").0.top());
        }
        // A card's own glass: its entries but the gliding glass's (drawn last) while that's on it.
        let own = |pane: &AgentsPane, n: u64| {
            let mut on = glasses_on(pane, key(n));
            if pane.view.glass.as_ref().is_some_and(|g| g.key == key(n)) {
                on.pop();
            }
            on.first().map_or(0.0, |g| g.1)
        };
        own_2.push(own(&pane, 2));
        own_1.push(own(&pane, 1));
    }
    // Along the rects between, steadily, to the new card.
    let between = tops.iter().filter(|y| **y > from.top() + 1.0 && **y < to.top() - 1.0).count();
    assert!(between >= 3, "through the rects between: {tops:?}");
    assert!(tops.windows(2).all(|w| w[1] >= w[0] - 0.01), "steadily: {tops:?}");
    assert_eq!(*tops.last().unwrap(), to.top(), "and onto it");
    // In the glide's time (frames are 0.05 s apart), and no sooner.
    let frames = (crate::agents::motion::GLASS_GLIDE / 0.05).round() as usize;
    let landed = tops.iter().position(|y| *y == to.top()).unwrap();
    assert!((frames - 1..=frames + 1).contains(&landed), "landed after {landed} frames, not about {frames}: {tops:?}");
    // The hand-off: no own glass jumps.
    for (name, own) in [("the old card's", &own_1), ("the new card's", &own_2)] {
        assert!(own.windows(2).all(|w| (w[1] - w[0]).abs() < 0.3), "{name} own glass pops: {own:?}");
    }
    assert!(own_1.last().unwrap() > &(GLASS_FAINT * 0.9), "the old card keeps its faint glass: {own_1:?}");
    assert!(own_2[0] > 0.05 && *own_2.last().unwrap() < 0.05, "the new card's own glass gives way: {own_2:?}");
    let _ = GLASS_FULL;
}

/// An agent coming on screen in another pane gets its faint glass gradually, from nothing.
#[test]
fn a_faint_glass_fades_in_from_nothing() {
    use crate::agents::view::paint::GLASS_FAINT;
    let ctx = context(true);
    let list = Agents::new(vec![agent(1, None), agent(2, None), agent(3, None)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.view.jumped = true;
    let before = Viewing { panes: vec![1], primary: Some(1), pinned: vec![] };
    for _ in 0..30 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &before);
    }
    assert!(glasses_on(&pane, key(3)).is_empty());
    let after = Viewing { panes: vec![1, 3], primary: Some(1), pinned: vec![] };
    let mut strengths = vec![0.0];
    for _ in 0..12 {
        frame_viewing(&ctx, &mut pane, &list, &mut time, vec![], &after);
        strengths.push(glasses_on(&pane, key(3)).first().map_or(0.0, |g| g.1));
    }
    assert!(strengths.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < GLASS_FAINT * 0.6), "fades in: {strengths:?}");
    assert!(strengths.iter().any(|s| *s > 0.01 && *s < GLASS_FAINT * 0.9), "through the strengths between: {strengths:?}");
    assert!((strengths.last().unwrap() - GLASS_FAINT).abs() < 0.01, "to faint: {strengths:?}");
}

/// Scrolling the list carries the glass with its card in the same frame: it never lags.
#[test]
fn the_glass_stays_on_its_card_while_the_list_scrolls() {
    let ctx = context(true);
    let list = Agents::new((1..30).map(|n| agent(n, None)).collect());
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.selected = Some(key(3));
    for _ in 0..20 {
        frame(&ctx, &mut pane, &list, &mut time, vec![]);
    }
    let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -40.0), modifiers: egui::Modifiers::NONE };
    let (mut moved, mut seen) = (false, 0);
    for i in 0..20 {
        let start = pane.scroll.pos;
        let events = if i < 6 { vec![egui::Event::PointerMoved(Pos2::new(300.0, 300.0)), wheel.clone()] } else { vec![] };
        frame(&ctx, &mut pane, &list, &mut time, events);
        moved |= pane.scroll.pos != start;
        let glass = glasses_on(&pane, key(3)).last().map(|g| g.0);
        if let Some(g) = glass {
            seen += 1;
            let card = row_rect(&pane, 3);
            assert!(
                (g.top() - card.top()).abs() < 0.5 && (g.bottom() - card.bottom()).abs() < 0.5,
                "frame {i}: the glass {g:?} lags its card {card:?}"
            );
        }
    }
    assert!(moved, "the list scrolled");
    assert_eq!(seen, 20, "the glass was drawn every frame");
}

/// Where each text line of row `n` is drawn (its centre's y, from the row's top), in order.
fn line_centres(shapes: &[egui::epaint::ClippedShape], pane: &AgentsPane, n: u64, width: f32) -> Vec<f32> {
    let r = row_rect(pane, n).intersect(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0)));
    let mut ys: Vec<f32> = texts_at(shapes)
        .iter()
        .filter(|(t, tr)| r.contains(tr.center()) && tr.left() > r.left() + 40.0 && t.chars().count() > 2)
        .map(|(_, tr)| tr.center().y - r.top())
        .collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
    ys
}

/// However narrow, a task-less card and a member's row are as tall as their padding and their
/// lines, which sit the same distance apart as on a wide pane, centred on the tile: no gap.
#[test]
fn a_narrow_card_and_member_row_are_as_tall_as_their_lines_with_no_gap() {
    use crate::agents::view::layout::Metrics;
    let mut lead = agent(1, None);
    // Names short enough for one line at 240 pt in any system sans (a longer one runs onto a
    // second line, as it should, and that card is three lines tall).
    lead.name = "Jobs".into();
    lead.cwd = Some(std::path::PathBuf::from("/home/u/code/jobs"));
    let mut member = helper(2, "part-1", None, 2);
    member.cwd = Some(std::path::PathBuf::from("/home/u/code/jobs"));
    let mut idle = agent(3, None);
    idle.name = "Dogs".into();
    let list = Agents::new(vec![lead, member, idle]);
    let mut gaps = Vec::new();
    for width in [240.0, 300.0, 700.0] {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let m = Metrics::for_width(width);
        let l = laid(&pane);
        let placed = |n: u64| l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap();
        for (n, pad) in [(1, m.agent_pad), (3, m.agent_pad), (2, m.sub_pad)] {
            let p = placed(n);
            let ys = line_centres(&shapes, &pane, n, width);
            assert_eq!(ys.len(), 2, "a{n} at {width}: its title and meta: {ys:?}");
            assert_eq!(p.rect.height(), 2.0 * pad + 2.0 * m.pitch, "a{n} at {width}: padding and two lines");
            // Centred on the tile.
            let mid = (ys[0] + ys[1]) / 2.0;
            assert!((mid - (p.avatar.center().y - p.rect.top())).abs() < 2.5, "a{n} at {width}: lines {ys:?} centred on the tile");
            gaps.push((n, width, ys[1] - ys[0]));
        }
    }
    let wide: Vec<f32> = gaps.iter().filter(|g| g.1 == 700.0).map(|g| g.2).collect();
    for (n, width, gap) in &gaps {
        let at_700 = gaps.iter().find(|g| g.0 == *n && g.1 == 700.0).unwrap().2;
        assert!((gap - at_700).abs() < 2.0, "a{n} at {width}: title to meta {gap}, at 700 {at_700} ({wide:?})");
    }
}

/// At every pane width from 200 to 1200 pt, the list keeps one vertical rhythm: a card with
/// a task, a task-less card, a member's row and a pipeline's card each have their lines one
/// pitch apart, starting a padding from the top (and, but for the step bar, ending a padding
/// from the bottom): no empty slots, no lines on each other. Cards are a card gap apart and
/// rows don't overlap. Every text is inside its row and its clip, so nothing is cut off at
/// the list's top; only the room across changes, cut short with an ellipsis.
#[test]
fn every_width_keeps_one_vertical_rhythm() {
    use crate::agents::view::layout::{CARD_GAP, Metrics};
    let folder = std::path::PathBuf::from("/home/u/code/a-project-with-a-rather-long-folder-name");
    let mut busy = agent(1, None);
    busy.session = Some("builder".into());
    busy.task = Some("Fix the flaky login test that fails on the staging box at night".into());
    busy.cwd = Some(folder.clone());
    let mut member = helper(2, "part-1", None, 2);
    member.task = Some("Reviewing the login fix against the plan".into());
    member.cwd = Some(folder.clone());
    let mut idle = agent(3, None);
    idle.name = "Dogs".into();
    idle.cwd = Some(folder.clone());
    let mut run = pipeline(4, Status::Working);
    run.name = "feature".into();
    run.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 is on the login fix and then the docs"));
    run.cwd = Some(folder);
    let list = Agents::new(vec![busy, member, idle, run]);
    let mut width = 200.0;
    while width <= 1200.0 {
        let ctx = context(false);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.toggle_team(key(1));
        settle(&ctx, &mut pane, &list, &mut time);
        let shapes = frame_wide(&ctx, &mut pane, &list, &mut time, width);
        let l = laid(&pane);
        let m: Metrics = l.layout.metrics;
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 600.0));
        // Every text inside its clip: nothing cut off at the top (or anywhere).
        fn walk(s: &egui::Shape, clip: Rect, out: &mut Vec<(String, Rect, Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
                // Its layout box (what a line is centred by), not its glyphs' ink.
                egui::Shape::Text(t) => out.push((t.galley.text().to_string(), Rect::from_min_size(t.pos, t.galley.size()), clip)),
                _ => {}
            }
        }
        let mut texts = Vec::new();
        shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut texts));
        for (t, r, clip) in &texts {
            if r.is_positive() && clip.intersects(*r) && screen.contains_rect(*r) {
                assert!(r.top() >= clip.top() - 0.5 && r.bottom() <= clip.bottom() + 0.5, "at {width}: {t:?} cut off by its clip: {r:?} in {clip:?}");
            }
        }
        // Cards a card gap apart (in a section), rows not on each other.
        for w in l.layout.cards.windows(2) {
            let gap = w[1].1.top() - w[0].1.bottom();
            assert!(gap >= CARD_GAP - 0.5, "at {width}: cards {gap} apart");
        }
        for w in l.layout.rows.windows(2) {
            assert!(w[1].rect.top() >= w[0].rect.bottom() - 0.5, "at {width}: rows overlap: {:?} {:?}", w[0].rect, w[1].rect);
        }
        for (n, pad, bottom) in [(1, m.agent_pad, true), (2, m.sub_pad, true), (3, m.agent_pad, true), (4, m.agent_pad, false)] {
            let p = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key(n)).unwrap();
            let r = row_rect(&pane, n);
            let text_left = p.avatar.right() - p.rect.left() + r.left();
            let mut ys: Vec<f32> = texts
                .iter()
                .filter(|(t, tr, _)| r.contains(tr.center()) && tr.left() >= text_left - 0.5 && t.chars().count() > 1)
                .map(|(_, tr, _)| tr.center().y - r.top())
                .collect();
            ys.sort_by(f32::total_cmp);
            ys.dedup_by(|a, b| (*a - *b).abs() < 6.0);
            assert!(ys.len() >= 2, "a{n} at {width}: its lines: {ys:?}");
            for w in ys.windows(2) {
                assert!((w[1] - w[0] - m.pitch).abs() < 1.0, "a{n} at {width}: lines {ys:?} not one pitch ({}) apart", m.pitch);
            }
            assert!((ys[0] - (pad + m.pitch / 2.0)).abs() < 1.0, "a{n} at {width}: first line at {} not a padding down", ys[0]);
            if bottom {
                let last = r.height() - ys[ys.len() - 1];
                assert!((last - (pad + m.pitch / 2.0)).abs() < 1.0, "a{n} at {width}: an empty slot under its lines ({ys:?} in {})", r.height());
            }
            // Inside its row, across.
            for (t, tr, _) in texts.iter().filter(|(_, tr, _)| r.contains(tr.center())) {
                assert!(tr.right() <= r.right() + 0.5, "a{n} at {width}: {t:?} runs out of its row");
            }
        }
        width += 20.0;
    }
}
