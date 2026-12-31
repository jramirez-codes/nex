//! A pinned pane on a tab switch: where its length differs between the two tabs (one has a
//! pane sharing its band) its card eases there from where it was last drawn on screen; where
//! it is the same, it stays perfectly still.

use std::time::{Duration, Instant};

use egui::{Color32, Event, Pos2, Rect, Shape, Vec2};

use super::{focused, phone, pinned, split};
use crate::app::actions::Action;
use crate::app::tests::{DESKTOP, PHONE, SETTLE, TestApp, btn, quiet_shell, repaint_delay};
use crate::config::{Config, TabAnimation};
use crate::pane::{Axis, Direction, PaneId};

const STYLES: [TabAnimation; 3] = [TabAnimation::Ink, TabAnimation::Glide, TabAnimation::None];

/// How far the card may be from a place and count as there.
const NEAR: f32 = 0.01;

/// Where the shown tab's motion drew pane `id` last frame.
fn drawn(s: &TestApp, id: PaneId) -> Rect {
    s.app.cur_tab().unwrap().motion.drawn(id).expect("not drawn")
}

fn near(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < NEAR && (a.max - b.max).length() < NEAR
}

/// Tab 0 has a pane under the pin, on the right, in its band; tab 1 has the pin alone there.
/// Tab 0 is shown: `(window, own pane, company, pin)`.
fn sharing(cfg: Config) -> (TestApp, PaneId, PaneId, PaneId) {
    let (mut s, left, pin) = pinned(cfg, DESKTOP);
    s.act(Action::FocusPane(left));
    let mid = split(&mut s, Axis::Horizontal);
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    s.act(Action::MovePane(mid, pin, Direction::Down));
    s.frames(SETTLE);
    (s, left, mid, pin)
}

/// Do `a`, which shows another tab, up to the first frame that draws that tab.
fn go(s: &mut TestApp, a: Action) {
    let from = s.app.frame.drawn_tab;
    s.app.pending.push(a);
    for _ in 0..3 {
        s.frames(1);
        if s.app.frame.drawn_tab != from {
            return;
        }
    }
    panic!("no other tab came on screen");
}

/// Go to tab `i` and check pane `pin` eases there: first at its old place, then steadily
/// between the two, last at its new one. Returns `(from, to)`.
fn eases_to(s: &mut TestApp, i: usize, pin: PaneId) -> (Rect, Rect) {
    let from = drawn(s, pin);
    go(s, Action::GotoTab(i));
    let to = s.card(pin);
    assert!(!near(from, to), "its place is the same in both");
    assert!(near(drawn(s, pin), from), "first frame: {:?}, not {from:?}", drawn(s, pin));
    let span = to.size() - from.size();
    let (mut last, mut between) = (0.0, 0);
    for f in 0..SETTLE {
        s.frames(1);
        let now = (drawn(s, pin).size() - from.size()).dot(span) / span.length_sq();
        assert!(now >= last - 1e-3 && now <= 1.0 + 1e-3, "frame {f}: {now} after {last}");
        between += usize::from(now > 0.05 && now < 0.95);
        last = now;
    }
    assert!(between >= 4, "only {between} frames in between");
    assert_eq!(drawn(s, pin), to, "the end");
    (from, to)
}

#[test]
fn it_eases_to_its_length_in_the_other_tab_both_ways_in_every_style() {
    for style in STYLES {
        let (mut s, _, _, pin) = sharing(Config { tab_animation: style, ..quiet_shell() });
        let (short, long) = eases_to(&mut s, 1, pin);
        assert!(long.height() > short.height() + 100.0, "{short:?} {long:?}");
        assert!((short.min - long.min).length() < 1.0 && (short.width() - long.width()).abs() < 1.0, "only its length changes");
        let (from, to) = eases_to(&mut s, 0, pin);
        assert!(near(from, long) && near(to, short));
    }
}

#[test]
fn along_the_top_of_a_phone_it_eases_too() {
    let (mut s, left, pin) = pinned(phone(), PHONE);
    s.act(Action::MovePane(pin, left, Direction::Up));
    s.act(Action::FocusPane(left));
    let mid = split(&mut s, Axis::Vertical);
    s.act(Action::NewTab);
    s.act(Action::GotoTab(0));
    s.act(Action::MovePane(mid, pin, Direction::Right));
    s.frames(SETTLE);
    let (short, long) = eases_to(&mut s, 1, pin);
    assert!(long.width() > short.width() + 50.0 && (long.height() - short.height()).abs() < 1.0, "{short:?} {long:?}");
    eases_to(&mut s, 0, pin);
}

#[test]
fn a_pin_with_the_same_place_in_both_tabs_never_moves() {
    let (mut s, left, _, pin) = sharing(quiet_shell());
    // Another pin, along the left, alone in its band in both tabs.
    s.act(Action::FocusPane(left));
    let still = split(&mut s, Axis::Horizontal);
    s.act(Action::ToggleSticky(still));
    s.act(Action::MovePane(still, left, Direction::Left));
    s.frames(SETTLE);
    let place = drawn(&s, still);
    for tab in [1, 0, 1] {
        go(&mut s, Action::GotoTab(tab));
        let mut moved = false;
        for f in 0..SETTLE {
            assert_eq!(drawn(&s, still), place, "tab {tab}, frame {f}");
            moved |= drawn(&s, pin) != s.card(pin);
            s.frames(1);
        }
        assert!(moved, "the pin with company moves");
    }
}

#[test]
fn an_interrupted_switch_goes_on_from_where_the_card_is() {
    let (mut s, _, _, pin) = sharing(quiet_shell());
    // Tab 2 has the pin at half its length too, but after its company instead of before it.
    s.act(Action::NewTab);
    let company = split(&mut s, Axis::Horizontal);
    s.act(Action::MovePane(company, pin, Direction::Up));
    s.act(Action::GotoTab(0));
    s.frames(SETTLE);
    // There and back, then on to others, never waiting for the card to arrive.
    for tab in [1, 0, 1, 2, 1, 2, 0] {
        let before = drawn(&s, pin);
        go(&mut s, Action::GotoTab(tab));
        assert!(near(drawn(&s, pin), before), "to {tab}: {:?} after {before:?}", drawn(&s, pin));
        s.frames(4);
        assert_ne!(drawn(&s, pin), s.card(pin), "to {tab}: still on its way");
    }
    s.frames(SETTLE);
    assert_eq!(drawn(&s, pin), s.card(pin));
}

#[test]
fn with_animations_off_it_is_in_its_place_at_once() {
    let (mut s, _, _, pin) = sharing(Config { animations: false, ..quiet_shell() });
    for tab in [1, 0] {
        let before = s.card(pin);
        go(&mut s, Action::GotoTab(tab));
        assert_ne!(s.card(pin), before);
        assert_eq!(drawn(&s, pin), s.card(pin));
    }
}

#[test]
fn its_terminal_is_resized_once_to_its_final_size() {
    let (mut s, _, _, pin) = sharing(quiet_shell());
    let size = |s: &TestApp| {
        let g = s.app.panes.terminal(pin).unwrap().size();
        (g.cols, g.lines)
    };
    for tab in [1, 0] {
        let mut last = size(&s);
        let (before, mut changes, mut moving) = (last, 0, 0);
        go(&mut s, Action::GotoTab(tab));
        for _ in 0..SETTLE {
            changes += usize::from(size(&s) != last);
            moving += usize::from(drawn(&s, pin) != s.card(pin));
            last = size(&s);
            s.frames(1);
        }
        assert_eq!(changes, 1, "{before:?} to {last:?}");
        assert!(moving > 4, "the card eased meanwhile");
    }
}

/// Where the frame `out` painted a cursor in the band of `pin`: its top.
fn cursor_top(s: &TestApp, out: &egui::FullOutput, pin: PaneId) -> f32 {
    let card = drawn_on_screen(s, pin);
    // Not that of a pane held small over the tabs.
    let full = s.app.pane_metrics(pin).height * 0.8;
    let mut tops = out.shapes.iter().rev().filter_map(|cs| match &cs.shape {
        Shape::Rect(r) if (r.fill == CURSOR || r.stroke.color == CURSOR) && r.rect.height() > full && card.contains(r.rect.center()) => {
            Some(r.rect.top())
        }
        _ => None,
    });
    // Pinned panes are painted after the tab's own.
    tops.next().unwrap_or_else(|| panic!("no cursor in {card:?}"))
}

const CURSOR: Color32 = Color32::from_rgb(255, 0, 255);

#[test]
fn its_text_moves_with_the_card_and_never_jumps() {
    let (mut s, left, _, pin) = sharing(Config { cursor_color: CURSOR, cursor_blink: false, ..quiet_shell() });
    s.act(Action::FocusPane(left));
    // More than a screen of output: the cursor is on the last row, in either length.
    let lines: String = (0..100).map(|i| format!("line {i}\r\n")).collect();
    s.print(pin, &lines);
    s.app.panes.terminal_mut(pin).unwrap().generation += 1;
    let row = s.app.frame.metrics.values().map(|m| m.height).fold(0.0, f32::max);
    for tab in [1, 0, 1] {
        s.frames(SETTLE);
        let out = s.frame(Vec::new());
        let mut last = cursor_top(&s, &out, pin);
        let (start, down) = (last, tab == 1);
        s.app.pending.push(Action::GotoTab(tab));
        for f in 0..SETTLE {
            let before = drawn(&s, pin);
            let out = s.frame(Vec::new());
            let (now, step) = (cursor_top(&s, &out, pin), (drawn(&s, pin).bottom() - before.bottom()).abs());
            assert!((now - last).abs() <= step + row + 0.5, "to {tab}, frame {f}: {last} to {now}, the card by {step}");
            assert!(if down { now >= last - 0.5 } else { now <= last + 0.5 }, "to {tab}, frame {f}: back from {last} to {now}");
            last = now;
        }
        assert!((last - start).abs() > 100.0, "it moved: {start} to {last}");
    }
}

/// The text a double click at `pos` selects in terminal `id`.
fn word_at(s: &mut TestApp, id: PaneId, pos: Pos2) -> Option<String> {
    s.click(pos);
    s.click(pos);
    s.app.panes.terminal(id).unwrap().selection_text()
}

#[test]
fn the_mouse_hits_the_row_it_is_over_while_the_card_eases() {
    let (mut s, _, _, pin) = sharing(Config { cursor_color: CURSOR, cursor_blink: false, ..quiet_shell() });
    let lines: String = (0..100).map(|i| format!("line{i}\r\n")).collect();
    s.print(pin, &(lines + "last"));
    s.app.panes.terminal_mut(pin).unwrap().generation += 1;
    s.frames(SETTLE);
    for tab in [1, 0] {
        go(&mut s, Action::GotoTab(tab));
        let out = s.frame(Vec::new());
        assert_ne!(drawn(&s, pin), s.card(pin), "to {tab}: on its way");
        // The cursor is painted just after the word on the last row.
        let y = cursor_top(&s, &out, pin) + 4.0;
        let (_, rect) = s.app.terminal_at(Pos2::new(s.card(pin).left() + 30.0, y)).expect("the pin's text");
        let t = s.app.panes.terminal(pin).unwrap();
        let m = s.app.pane_metrics(pin);
        let (point, ..) = crate::render::point_at(Pos2::new(rect.left() + 2.0, y), rect, m, t);
        assert_eq!(point.line, t.term.lock().grid().cursor.point.line, "to {tab}");
        s.frames(SETTLE);
    }
    // A double click right after a switch takes the word under it.
    go(&mut s, Action::GotoTab(1));
    let out = s.frame(Vec::new());
    let at = Pos2::new(s.card(pin).left() + 20.0, cursor_top(&s, &out, pin) + 4.0);
    assert!(word_at(&mut s, pin, at).is_some_and(|w| w.starts_with("last") || w.starts_with("line")), "a word of the rows there");
}

#[test]
fn while_the_card_eases_only_what_shows_of_its_terminal_takes_the_mouse() {
    let (mut s, _, company, pin) = sharing(quiet_shell());
    let lines: String = (0..100).map(|i| format!("line{i}\r\n")).collect();
    s.print(pin, &lines);
    for tab in [1, 0] {
        go(&mut s, Action::GotoTab(tab));
        let mut covered = 0;
        for f in 0..SETTLE {
            let (card, x) = (drawn(&s, pin), drawn(&s, pin).center().x);
            let hit = |y: f32| s.app.terminal_at(Pos2::new(x, y)).map(|(id, _)| id);
            assert_ne!(hit(card.top() + 6.0), Some(pin), "to {tab}, frame {f}: its header");
            assert_eq!(hit(card.top() + 60.0), Some(pin), "to {tab}, frame {f}");
            // Over the pane under it, in what the card still covers of it.
            assert_eq!(hit(card.bottom() - 20.0), Some(pin), "to {tab}, frame {f}: the card's end");
            assert_ne!(hit(card.bottom() + 2.0), Some(pin), "to {tab}, frame {f}: below the card");
            if tab == 0 {
                let header = s.card(company).top() + 6.0;
                covered += usize::from(header < card.bottom());
                if header > card.bottom() {
                    assert_eq!(hit(header), None, "frame {f}: the header of the pane below");
                }
            }
            s.frames(1);
        }
        assert!(tab == 1 || covered > 0, "the card covered the other pane at first");
    }
}

#[test]
fn a_drag_across_the_easing_ends_on_the_row_it_is_let_go_over() {
    let (mut s, _, _, pin) = sharing(quiet_shell());
    let lines: String = (0..100).map(|i| format!("line{i}\r\n")).collect();
    s.print(pin, &lines);
    go(&mut s, Action::GotoTab(1));
    let at = drawn(&s, pin).left_top() + Vec2::new(12.0, 120.0);
    s.frame(vec![Event::PointerMoved(at), btn(at, true)]);
    s.frames(SETTLE);
    let to = at + Vec2::new(30.0, 0.0);
    s.frame(vec![Event::PointerMoved(to)]);
    let (_, rect) = s.app.terminal_at(to).unwrap();
    let t = s.app.panes.terminal(pin).unwrap();
    let (point, ..) = crate::render::point_at(to, rect, s.app.pane_metrics(pin), t);
    let term = t.term.lock();
    let range = term.selection.as_ref().and_then(|r| r.to_range(&term)).expect("a selection");
    assert!(range.start.line == point.line || range.end.line == point.line, "{range:?} {point:?}");
}

#[test]
fn it_asks_for_no_more_frames_once_it_is_there() {
    let (mut s, _, _, pin) = sharing(Config { cursor_blink: false, ..quiet_shell() });
    // The start-up animations run on the same clock.
    s.t += 60.0;
    s.frames(2);
    s.finish_proc_poll();
    go(&mut s, Action::GotoTab(1));
    assert_ne!(drawn(&s, pin), s.card(pin));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let out = s.frame(Vec::new());
        if drawn(&s, pin) != s.card(pin) {
            assert_eq!(repaint_delay(&out), Duration::ZERO, "on its way");
        } else if repaint_delay(&out) > Duration::ZERO {
            break;
        }
        // Something else (a process read) may want a frame just now.
        assert!(Instant::now() < deadline, "it never stops asking for frames");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_pin_that_was_not_on_screen_appears_in_place() {
    let (mut s, left, _, pin) = sharing(quiet_shell());
    go(&mut s, Action::GotoTab(1));
    s.frames(SETTLE);
    go(&mut s, Action::GotoTab(0));
    s.act(Action::ToggleZoomPane(left));
    s.frames(SETTLE);
    go(&mut s, Action::GotoTab(1));
    for f in 0..SETTLE {
        assert_eq!(drawn(&s, pin), s.card(pin), "frame {f}");
        s.frames(1);
    }
}

#[test]
fn a_zoomed_pin_shrinks_to_its_place_in_the_other_tab_and_back() {
    let (mut s, _, _, pin) = sharing(quiet_shell());
    s.act(Action::ToggleZoomPane(pin));
    s.frames(SETTLE);
    let full = s.app.frame.content_area;
    let (from, _) = eases_to(&mut s, 1, pin);
    assert!(near(from, full), "{from:?} {full:?}");
    let (_, to) = eases_to(&mut s, 0, pin);
    assert!(near(to, full), "{to:?} {full:?}");
}

#[test]
fn closing_the_tab_with_the_company_grows_it_from_where_it_was() {
    let (mut s, _, _, pin) = sharing(quiet_shell());
    let before = drawn(&s, pin);
    go(&mut s, Action::CloseTab(0));
    assert!(near(drawn(&s, pin), before), "{:?} after {before:?}", drawn(&s, pin));
    assert!(s.card(pin).height() > before.height() + 100.0);
    s.frames(SETTLE);
    assert_eq!(drawn(&s, pin), s.card(pin));
}

#[test]
fn a_switch_while_the_pin_is_still_moving_goes_on_from_there() {
    let (mut s, left, _, pin) = sharing(quiet_shell());
    s.act(Action::MovePane(pin, left, Direction::Left));
    s.frames(2);
    let before = drawn(&s, pin);
    assert_ne!(before, s.card(pin), "moving");
    go(&mut s, Action::GotoTab(1));
    assert!(near(drawn(&s, pin), before), "{:?} after {before:?}", drawn(&s, pin));
    s.frames(SETTLE);
    assert_eq!(drawn(&s, pin), s.card(pin));
}

#[test]
fn unpinned_mid_way_it_goes_on_to_its_place() {
    let (mut s, _, _, pin) = sharing(quiet_shell());
    go(&mut s, Action::GotoTab(1));
    s.frames(4);
    let mut last = drawn(&s, pin).height();
    assert_ne!(drawn(&s, pin), s.card(pin), "on its way");
    s.app.pending.push(Action::ToggleSticky(pin));
    for f in 0..SETTLE {
        s.frames(1);
        let now = drawn(&s, pin).height();
        assert!(now >= last - NEAR && now - last < 80.0, "frame {f}: {now} after {last}");
        last = now;
    }
    assert!(!s.app.is_sticky(pin));
    assert_eq!(drawn(&s, pin), s.card(pin));
}

#[test]
fn in_a_tab_opened_by_a_pane_held_over_it_it_eases() {
    let (mut s, left, _, pin) = sharing(quiet_shell());
    let other = s.app.tabs[1].uid;
    let (from, over) = (s.header(left), s.tab_at(other));
    s.grab(from, over);
    let mut before = drawn(&s, pin);
    for _ in 0..200 {
        s.frames(1);
        if s.app.frame.drawn_tab == Some(other) {
            break;
        }
        before = drawn_on_screen(&s, pin);
    }
    assert_eq!(s.shown_uid(), other);
    assert!(near(drawn(&s, pin), before), "{:?} after {before:?}", drawn(&s, pin));
    s.frames(4);
    assert!(drawn(&s, pin).height() > before.height() && drawn(&s, pin) != s.card(pin));
    s.release(over);
    assert_eq!(drawn(&s, pin), s.card(pin));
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
    let (mut s, _, m, r) = super::two_pins();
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

/// Where the last frame drew pane `id`, whichever tab is shown now.
fn drawn_on_screen(s: &TestApp, id: PaneId) -> Rect {
    s.app.frame.drawn_cards.iter().find(|d| d.id == id).expect("not drawn").card
}

#[test]
fn the_agents_and_files_tabs_ease_it_too() {
    for open in [Action::ToggleAgentsTab, Action::ToggleExplorer] {
        let (mut s, _, _, pin) = sharing(quiet_shell());
        let before = drawn(&s, pin);
        go(&mut s, open);
        assert!(s.card(pin).height() > before.height() + 100.0, "it has no company there");
        assert!(near(drawn(&s, pin), before), "{:?} after {before:?}", drawn(&s, pin));
        s.frames(SETTLE);
        assert_eq!(drawn(&s, pin), s.card(pin));
        eases_to(&mut s, 0, pin);
    }
}
