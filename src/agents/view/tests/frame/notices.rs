//! Whole frames: host notices above the list, their dismissal and swipes, and the list below them.

use super::*;

#[test]
fn a_host_notice_fades_out_once_the_host_is_back() {
    use crate::ui::overlays::notice::{FADE, Notice, Tone};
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
fn note(key: &str, title: &str, detail: &str) -> crate::ui::overlays::notice::Notice {
    crate::ui::overlays::notice::Notice {
        key: key.into(),
        title: title.into(),
        detail: detail.into(),
        tone: crate::ui::overlays::notice::Tone::Warning,
    }
}

/// Press, move through `path` and release with the pointer, a frame each, then a frame at
/// rest, showing `notes`.
fn pointer_path(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    time: &mut f64,
    notes: &[crate::ui::overlays::notice::Notice],
    path: &[Pos2],
) {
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
    use crate::ui::overlays::notice::FADE;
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
