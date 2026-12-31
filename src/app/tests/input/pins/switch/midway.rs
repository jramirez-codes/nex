//! A pinned pane easing after a tab switch when something else happens on the way: a pane drag
//! opens a tab or goes back, a split or a close, a drop preview, another pin in its path.

use egui::{Event, Pos2, Rect, Shape, Vec2};

use super::super::{focused, pinned, two_pins};
use super::{CURSOR, cursor_top, drawn, drawn_on_screen, go, near, sharing};
use crate::app::PANE_GAP;
use crate::app::actions::Action;
use crate::app::tests::{DESKTOP, SETTLE, TestApp, btn, quiet_shell};
use crate::config::{Config, TabAnimation};
use crate::pane::{Axis, PaneId};

#[test]
fn in_a_tab_opened_by_a_pane_held_over_it_it_eases() {
    // With company in its band, and without: the tab's only other pane is held, so the preview
    // has the pin across the whole width.
    for company in [true, false] {
        let (mut s, left, pin) = if company {
            let (s, left, _, pin) = sharing(quiet_shell());
            (s, left, pin)
        } else {
            let (mut s, left, pin) = pinned(quiet_shell(), DESKTOP);
            s.act(Action::NewTab);
            s.act(Action::GotoTab(0));
            s.frames(SETTLE);
            (s, left, pin)
        };
        let (home, other) = (s.shown_uid(), s.app.tabs[1].uid);
        let (from, over) = (s.header(left), s.tab_at(other));
        s.grab(from, over);
        s.hold(0.3);
        let mut before = drawn_on_screen(&s, pin);
        assert!((before.width() - s.app.frame.content_area.width()).abs() < 1.0, "the preview: {before:?}");
        // The tab changes in the middle of a frame that still draws the old one.
        for _ in 0..200 {
            before = drawn_on_screen(&s, pin);
            s.frames(1);
            if s.shown_uid() == other {
                break;
            }
        }
        assert_eq!((s.shown_uid(), s.app.frame.drawn_tab), (other, Some(home)));
        assert!(near(drawn_on_screen(&s, pin), before), "opening: {:?} after {before:?}", drawn_on_screen(&s, pin));
        s.frames(1);
        assert_eq!(s.app.frame.drawn_tab, Some(other));
        assert!(near(drawn_on_screen(&s, pin), before), "opened: {:?} after {before:?}", drawn_on_screen(&s, pin));
        s.frames(4);
        let (now, to) = (drawn(&s, pin), s.card(pin));
        assert!(now.width() < before.width() && now.width() > to.width(), "on its way: {now:?} to {to:?}");
        // Let go on the pane's own tab, mid-way: back the same way.
        let own = s.tab_at(home);
        s.frame(vec![Event::PointerMoved(own)]);
        let before = drawn_on_screen(&s, pin);
        s.frame(vec![btn(own, false)]);
        assert_eq!((s.shown_uid(), s.app.frame.drawn_tab), (home, Some(other)));
        assert!(near(drawn_on_screen(&s, pin), before), "let go: {:?} after {before:?}", drawn_on_screen(&s, pin));
        s.frames(1);
        assert_eq!(s.app.frame.drawn_tab, Some(home));
        assert!(near(drawn_on_screen(&s, pin), before), "back: {:?} after {before:?}", drawn_on_screen(&s, pin));
        s.frames(SETTLE);
        assert_eq!(drawn(&s, pin), s.card(pin));
    }
}

#[test]
fn a_pane_the_pin_covers_a_corner_of_keeps_all_the_rest_of_its_card() {
    // The preview has the pin across the whole width, over the company. In the tab that opens it
    // eases to its column, off the pane beside it, while it grows down.
    let (mut s, left, _, pin) = sharing(Config { tab_animation: TabAnimation::None, ..quiet_shell() });
    let other = s.app.tabs[1].uid;
    let (from, over) = (s.header(left), s.tab_at(other));
    s.grab(from, over);
    let mut corners = 0;
    for f in 0..200 {
        let out = s.frame(Vec::new());
        if s.app.frame.drawn_tab != Some(other) {
            continue;
        }
        let hole = drawn(&s, pin).expand(PANE_GAP);
        if near(drawn(&s, pin), s.card(pin)) {
            break;
        }
        let own = s.order().into_iter().find(|p| *p != pin).unwrap();
        let card = drawn(&s, own);
        corners += usize::from(hole.min.x > card.min.x + 1.0 && hole.min.x < card.max.x - 1.0 && hole.max.y < card.max.y - 1.0);
        // The card's background: its shadow, tint and rim in one shape.
        let is_card = |s: &Shape| {
            matches!(s, Shape::Vec(_)) && s.visual_bounding_rect().contains_rect(card) && card.expand(20.0).contains_rect(s.visual_bounding_rect())
        };
        let fills: Vec<Rect> = out.shapes.iter().filter(|cs| is_card(&cs.shape)).map(|cs| cs.clip_rect).collect();
        for (x, y) in (0..40).flat_map(|x| (0..40).map(move |y| (x, y))) {
            let p = card.min + card.size() * Vec2::new((x as f32 + 0.5) / 40.0, (y as f32 + 0.5) / 40.0);
            // Not on the cut itself.
            if hole.expand(0.5).contains(p) != hole.shrink(0.5).contains(p) {
                continue;
            }
            let layers = fills.iter().filter(|c| c.contains(p)).count();
            assert_eq!(layers, usize::from(!hole.contains(p)), "frame {f}: at {p:?}, the pin over {hole:?}");
        }
    }
    assert!(corners > 3, "the pin covered a corner in only {corners} frames");
}

/// `n` frames, each of which moves the pin's card by at most a frame's worth of easing and its
/// cursor no further than the card's end, give or take a row.
fn steadily(s: &mut TestApp, pin: PaneId, last: &mut (Rect, f32), n: usize, what: &str) {
    let row = s.app.pane_metrics(pin).height;
    for f in 0..n {
        let out = s.frame(Vec::new());
        let (card, cursor) = (drawn_on_screen(s, pin), cursor_top(s, &out, pin));
        let step = (card.bottom() - last.0.bottom()).abs() + (card.top() - last.0.top()).abs();
        assert!(step < 110.0, "{what}, frame {f}: the card from {:?} to {card:?}", last.0);
        assert!((cursor - last.1).abs() <= step + row + 0.5, "{what}, frame {f}: the cursor from {} to {cursor}, the card by {step}", last.1);
        *last = (card, cursor);
    }
}

/// [`sharing`], the pin's terminal full of output.
fn full_pin() -> (TestApp, PaneId, PaneId, PaneId, (Rect, f32)) {
    let (mut s, left, mid, pin) = sharing(Config { cursor_color: CURSOR, cursor_blink: false, ..quiet_shell() });
    let lines: String = (0..100).map(|i| format!("line{i}\r\n")).collect();
    s.print(pin, &lines);
    s.app.panes.terminal_mut(pin).unwrap().generation += 1;
    s.frames(SETTLE);
    let out = s.frame(Vec::new());
    let at = (drawn(&s, pin), cursor_top(&s, &out, pin));
    (s, left, mid, pin, at)
}

#[test]
fn a_split_or_a_close_mid_way_does_not_make_its_text_jump() {
    for tab in [1, 0] {
        let (mut s, _, _, pin, mut last) = full_pin();
        if tab == 0 {
            s.app.pending.push(Action::GotoTab(1));
            steadily(&mut s, pin, &mut last, SETTLE, "there");
        }
        s.app.pending.push(Action::GotoTab(tab));
        steadily(&mut s, pin, &mut last, 6, "switched");
        let own = s.order().into_iter().find(|p| *p != pin).unwrap();
        s.app.pending.push(Action::SplitPane(own, Axis::Horizontal));
        steadily(&mut s, pin, &mut last, 4, "split");
        assert_ne!(drawn(&s, pin), s.card(pin), "still on its way");
        let new = focused(&s);
        s.app.pending.push(Action::ClosePane(new));
        steadily(&mut s, pin, &mut last, SETTLE, "closed");
        assert_eq!(drawn(&s, pin), s.card(pin));
    }
}

#[test]
fn a_pin_coming_from_a_zoom_goes_on_scaling_through_a_split() {
    let (mut s, _, _, pin, _) = full_pin();
    s.act(Action::ToggleZoomPane(pin));
    s.frames(SETTLE);
    go(&mut s, Action::GotoTab(1));
    let scaled = |s: &TestApp| s.app.frame.drawn_cards.iter().find(|d| d.id == pin).unwrap().scaled;
    s.frames(4);
    assert!(scaled(&s));
    let own = s.order().into_iter().find(|p| *p != pin).unwrap();
    s.app.pending.push(Action::SplitPane(own, Axis::Vertical));
    s.frames(4);
    assert!(drawn(&s, pin) != s.card(pin) && scaled(&s), "still on its way");
    s.frames(SETTLE);
    assert!(!scaled(&s));
}

#[test]
fn a_pane_held_over_a_tab_and_let_go_on_nothing_takes_the_pin_back_without_a_jump() {
    // Let go at once, mid-way or after the pin has settled in the tab that opened.
    for wait in [0, 5, SETTLE] {
        let (mut s, left, _, pin, mut last) = full_pin();
        let other = s.app.tabs[1].uid;
        let home = s.shown_uid();
        let (from, over) = (s.header(left), s.tab_at(other));
        s.grab(from, over);
        for _ in 0..200 {
            steadily(&mut s, pin, &mut last, 1, "held");
            if s.app.frame.drawn_tab == Some(other) {
                break;
            }
        }
        assert_eq!(s.app.frame.drawn_tab, Some(other));
        steadily(&mut s, pin, &mut last, wait, "opened");
        let own = s.tab_at(home);
        s.frame(vec![Event::PointerMoved(own)]);
        steadily(&mut s, pin, &mut last, 1, "over its own tab");
        // The frame of the release is one of those looked at.
        let out = s.frame(vec![btn(own, false)]);
        let now = (drawn_on_screen(&s, pin), cursor_top(&s, &out, pin));
        assert!((now.0.bottom() - last.0.bottom()).abs() < 110.0, "let go after {wait}: {:?} to {:?}", last.0, now.0);
        last = now;
        steadily(&mut s, pin, &mut last, SETTLE, "let go");
        assert_eq!(s.shown_uid(), home);
        assert_eq!(drawn(&s, pin), s.card(pin));
    }
}

#[test]
fn a_drop_preview_mid_way_does_not_make_its_text_jump() {
    let (mut s, left, _, pin, mut last) = full_pin();
    let other = s.app.tabs[1].uid;
    let (from, over) = (s.header(left), s.tab_at(other));
    s.grab(from, over);
    for _ in 0..200 {
        steadily(&mut s, pin, &mut last, 1, "held");
        if s.app.frame.drawn_tab == Some(other) {
            break;
        }
    }
    let own = s.order().into_iter().find(|p| *p != pin).unwrap();
    let under = Pos2::new(s.card(own).left() + 10.0, s.card(own).center().y);
    // The pin's end: its preview makes room there, and stays for as long as the pane is held.
    let end = Pos2::new(s.card(pin).center().x, s.card(pin).bottom() - 10.0);
    for (at, what) in [(end, "at the pin's end"), (under, "beside its own")] {
        s.app.input.pane_drag.as_mut().unwrap().at = at;
        s.frame(vec![Event::PointerMoved(at)]);
        let now = drawn(&s, pin);
        assert!((now.bottom() - last.0.bottom()).abs() < 110.0, "{what}: {:?} to {now:?}", last.0);
        // Only the first frame's cursor is not looked at; the next is held against the last seen.
        steadily(&mut s, pin, &mut last, SETTLE, what);
    }
}

#[test]
fn a_pin_shrinking_from_a_zoom_goes_over_the_other_pin_and_hides_it() {
    let (mut s, _, m, r) = two_pins();
    s.app.cfg.cursor_color = CURSOR;
    for (zoomed, still) in [(m, r), (r, m)] {
        for (_, t) in s.app.panes.terminals_mut() {
            t.generation += 1;
        }
        s.act(Action::GotoTab(0));
        s.act(Action::ToggleZoomPane(zoomed));
        s.frames(SETTLE);
        go(&mut s, Action::GotoTab(1));
        let mut covered = 0;
        for f in 0..SETTLE {
            let out = s.frame(Vec::new());
            let card = drawn(&s, zoomed);
            if card == s.card(zoomed) {
                break;
            }
            covered += usize::from(card.intersect(s.card(still)).is_positive());
            assert_eq!(s.app.frame.card_rects.last().unwrap().0, zoomed, "frame {f}: painted last");
            let cursors = out.shapes.iter().filter(|cs| match &cs.shape {
                Shape::Rect(r) => (r.fill == CURSOR || r.stroke.color == CURSOR) && r.rect.intersect(cs.clip_rect).intersect(card).is_positive(),
                _ => false,
            });
            assert_eq!(cursors.count(), 1, "frame {f}: only its own cursor shows in it");
        }
        assert!(covered > 3, "it covered the other pin");
        s.act(Action::GotoTab(0));
        s.act(Action::ToggleZoomPane(zoomed));
    }
}
