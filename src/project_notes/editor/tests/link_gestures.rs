//! Links by what a real finger sends, and in a table that shows its source.

use egui::{CursorIcon, Event, PointerButton, Pos2, TouchDeviceId, TouchId, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::rules::random::Rng;
use crate::project_notes::editor::tests::{CTRL, NONE, Rig, laid_out, layout_of};

const TEXT: &str = "https://a.example/b";
const BARE: &str = "https://a.example/c";
/// Links in a line and in a table's cells, and a last line for the caret.
const NOTE: &str = "see [text](https://a.example/b) here\n\n| [text](https://a.example/b) | k |\n|---|---|\n| one | https://a.example/c |\n\nfar";
/// The caret's line that leaves the table rendered.
const FAR: usize = 6;
/// A column on each link of [`NOTE`], by line.
const ON: [(usize, usize, &str); 3] = [(0, 6, TEXT), (2, 4, TEXT), (4, 16, BARE)];

/// Where the char at `col` of `line` is on screen.
fn spot(e: &Editor, line: usize, col: usize) -> Pos2 {
    let lay = layout_of(e);
    let r = lay.caret_rect(line, col);
    Pos2::new(lay.left + r.min.x + 2.0, r.center().y - e.scroll.pos)
}

/// The finger in `phase` at `pos`, in a frame `dt` seconds after the last.
fn touch(rig: &mut Rig, e: &mut Editor, phase: TouchPhase, pos: Pos2, dt: f64) {
    // (The rig's own step is 0.05 s.)
    rig.time += dt - 0.05;
    rig.touch(e, phase, pos);
}

/// A tap as Android sends it at 60 Hz: down at `at`, a move every frame (moved or not) through each
/// of `path` (from `at`), and up at the last. Long enough after the last one not to be a double tap.
fn finger(rig: &mut Rig, e: &mut Editor, at: Pos2, path: &[Vec2]) {
    rig.time += 1.0;
    touch(rig, e, TouchPhase::Start, at, 1.0 / 60.0);
    for d in path {
        touch(rig, e, TouchPhase::Move, at + *d, 1.0 / 60.0);
    }
    touch(rig, e, TouchPhase::End, at + path.last().copied().unwrap_or_default(), 1.0 / 60.0);
    rig.frame(e, vec![]);
}

/// `n` moves in a straight line that end `to` from where they began.
fn roll(to: Vec2, n: usize) -> Vec<Vec2> {
    (1..=n).map(|k| to * (k as f32 / n as f32)).collect()
}

fn click(rig: &mut Rig, e: &mut Editor, at: Pos2, ctrl: bool) {
    let modifiers = if ctrl { CTRL } else { NONE };
    rig.time += 1.0;
    rig.modifiers = modifiers;
    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers };
    for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
        rig.frame(e, events);
    }
    rig.modifiers = NONE;
}

#[test]
fn a_tap_whose_finger_rolls_a_little_opens_a_link() {
    for (line, col, address) in ON {
        for to in [Vec2::ZERO, Vec2::new(0.0, 5.0), Vec2::new(7.0, 0.0), Vec2::new(-5.0, 7.0), Vec2::new(0.0, 9.5)] {
            let mut rig = Rig::new();
            rig.touch = true;
            // A phone's Ctrl, armed on its keyboard button: taps on links open them.
            rig.ctrl = true;
            let (mut e, _) = laid_out(&mut rig, NOTE, FAR);
            let at = spot(&e, line, col);
            finger(&mut rig, &mut e, at, &roll(to, 6));
            assert_eq!(rig.opened, [address], "line {line}, rolled {to:?}");
            assert_eq!(e.caret(), (FAR, 0));
            assert!(!e.has_selection() && !rig.edited);
        }
    }
}

#[test]
fn a_finger_that_scrolls_comes_back_or_rests_opens_nothing() {
    let away = Vec2::new(0.0, 14.0);
    let there_and_back = [roll(away, 3), vec![Vec2::ZERO]].concat();
    let rests = vec![Vec2::new(0.0, 8.0); 40];
    for path in [roll(away, 6), there_and_back, rests] {
        let mut rig = Rig::new();
        rig.touch = true;
        // A phone's Ctrl, armed on its keyboard button: taps on links open them.
        rig.ctrl = true;
        let (mut e, _) = laid_out(&mut rig, NOTE, FAR);
        let at = spot(&e, 0, 6);
        finger(&mut rig, &mut e, at, &path);
        assert!(rig.opened.is_empty(), "{path:?}: {:?}", rig.opened);
    }
}

#[test]
fn a_double_tap_that_rolls_opens_a_link_once() {
    for (first, second) in [(0.0, 8.0), (8.0, 0.0), (8.0, 8.0)] {
        let mut rig = Rig::new();
        rig.touch = true;
        // A phone's Ctrl, armed on its keyboard button: taps on links open them.
        rig.ctrl = true;
        let (mut e, _) = laid_out(&mut rig, NOTE, FAR);
        let at = spot(&e, 0, 6);
        for x in [first, second] {
            touch(&mut rig, &mut e, TouchPhase::Start, at, 0.05);
            touch(&mut rig, &mut e, TouchPhase::Move, at + Vec2::new(x, 0.0), 0.05);
            touch(&mut rig, &mut e, TouchPhase::End, at + Vec2::new(x, 0.0), 0.02);
        }
        assert_eq!(rig.opened, [TEXT], "{first} then {second}");
    }
}

/// Random fingers on a link: it opens exactly when the finger never went as far as a scroll does,
/// and was up before a long press.
#[test]
fn random_fingers_open_a_link_only_by_a_tap() {
    let mut r = Rng(0x5EED_0F11);
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, "[some text](https://a.example/b)\n\nfar", 2);
    let (mut taps, mut others) = (0, 0);
    for step in 0..600 {
        // Whatever the last finger scrolled or selected is over.
        e.clear_selection();
        e.set_caret(2, 0);
        for _ in 0..4 {
            rig.frame(&mut e, vec![]);
        }
        rig.opened.clear();
        let reach = r.pick(&[3.0_f32, 8.0, 14.0]);
        let mut offset = || (r.below(1000) as f32 / 500.0 - 1.0) * reach;
        let path: Vec<Vec2> = (0..5).map(|_| Vec2::new(offset(), offset())).collect();
        let n = r.pick(&[1, 5, 5, 30]);
        let path: Vec<Vec2> = (0..n).map(|k| path[k % path.len()]).collect();
        let far = path.iter().map(|d| d.length()).fold(0.0, f32::max);
        // Too near a limit to say which side of it rounding puts them.
        if (far - 10.0).abs() < 0.1 {
            continue;
        }
        let at = spot(&e, 0, 4);
        finger(&mut rig, &mut e, at, &path);
        let tap = far < 10.0 && n < 20;
        assert_eq!(rig.opened.len(), usize::from(tap), "step {step}: {far} points in {n} moves");
        *if tap { &mut taps } else { &mut others } += 1;
    }
    assert!(taps > 100 && others > 100, "{taps} taps, {others} others");
}

#[test]
fn a_table_that_shows_its_source_has_its_links() {
    // Line, column, and what is there: a link's text, its address, a bare one; plain text and syntax.
    let at = [(2, 4, Some(TEXT)), (2, 14, Some(TEXT)), (4, 16, Some(BARE)), (4, 2, None), (2, 2, None), (3, 2, None)];
    for (line, col, address) in at {
        for tap in [false, true] {
            let mut rig = Rig::new();
            (rig.touch, rig.ctrl) = (tap, tap);
            let (mut e, _) = laid_out(&mut rig, NOTE, 3);
            assert!(layout_of(&e).lines[line].raw);
            let p = spot(&e, line, col);
            if tap {
                finger(&mut rig, &mut e, p, &roll(Vec2::new(0.0, 7.0), 4));
            } else {
                click(&mut rig, &mut e, p, true);
            }
            assert_eq!(rig.opened, Vec::from_iter(address), "{line}:{col}, tap {tap}");
            if address.is_some() {
                assert_eq!(e.caret(), (3, 0));
            }
        }
    }
}

#[test]
fn ctrl_click_opens_a_cells_link_after_a_click_opened_the_table() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, NOTE, FAR);
    let at = spot(&e, 4, 16);
    click(&mut rig, &mut e, at, false);
    assert!(rig.opened.is_empty() && layout_of(&e).lines[4].raw);
    let (caret, at) = (e.caret(), spot(&e, 4, 16));
    click(&mut rig, &mut e, at, true);
    assert_eq!(rig.opened, [BARE]);
    assert_eq!(e.caret(), caret);
}

/// Whatever is in its cells, a table has the same links rendered and as its source.
#[test]
fn random_tables_have_the_same_links_open_and_closed() {
    const PIECES: [&str; 14] = [
        "a",
        " ",
        "https://a.example/x",
        "[t](https://a.example/y)",
        "[",
        "](",
        ")",
        "**",
        "`",
        "\\|",
        "|",
        "->",
        "é",
        "[u](https://a.example/p\\|q)",
    ];
    let mut r = Rng(0x7AB1_E5EE);
    let mut linked = 0;
    for _ in 0..250 {
        let row: String = (0..1 + r.below(8)).map(|_| r.pick(&PIECES)).collect();
        let text = format!("| k | v |\n|---|---|\n| {row} |\n\nfar");
        let mut rig = Rig::new();
        let (closed, _) = laid_out(&mut rig, &text, 4);
        let (open, _) = laid_out(&mut rig, &text, 0);
        let (lay, source) = (layout_of(&closed), layout_of(&open));
        assert!(source.lines[2].raw);
        let under = |e: &Editor, line: usize, col: usize| {
            let r = layout_of(e).caret_rect(line, col);
            e.link_under(Vec2::new(r.min.x + 0.5, r.center().y))
        };
        for cell in &lay.lines[2].table.as_ref().unwrap().cells {
            for s in cell.spans.iter().filter(|s| !s.arrow) {
                for col in s.src.clone().map(|c| cell.cols.start + c) {
                    let shown = under(&closed, 2, col);
                    linked += usize::from(shown.is_some());
                    assert_eq!(under(&open, 2, col), shown, "{row:?} at {col}");
                }
            }
        }
    }
    assert!(linked > 1000, "{linked}");
}

/// In a slow frame, one finger's lift and the next one's press come together: the lift is no tap of
/// the finger that just landed.
#[test]
fn a_finger_that_lands_as_another_lifts_opens_nothing_until_it_taps() {
    for first in [Vec2::new(40.0, 0.0), Vec2::new(0.0, 9.0), Vec2::ZERO] {
        for scrolls in [true, false] {
            let mut rig = Rig::new();
            rig.touch = true;
            // A phone's Ctrl, armed on its keyboard button: taps on links open them.
            rig.ctrl = true;
            let (mut e, _) = laid_out(&mut rig, NOTE, FAR);
            let (plain, link) = (spot(&e, 0, 1), spot(&e, 0, 6));
            touch(&mut rig, &mut e, TouchPhase::Start, plain, 0.016);
            for d in roll(first, 4) {
                touch(&mut rig, &mut e, TouchPhase::Move, plain + d, 0.016);
            }
            let finger = |id, phase, pos| Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None };
            let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
            let up = plain + first;
            let both = [
                finger(0, TouchPhase::End, up),
                button(up, false),
                Event::PointerGone,
                finger(0, TouchPhase::Start, link),
                Event::PointerMoved(link),
                button(link, true),
            ];
            rig.frame(&mut e, both.to_vec());
            assert!(rig.opened.is_empty(), "after {first:?}, on landing: {:?}", rig.opened);
            let to = Vec2::new(0.0, if scrolls { 40.0 } else { 8.0 });
            for d in roll(to, 4) {
                touch(&mut rig, &mut e, TouchPhase::Move, link + d, 0.016);
            }
            touch(&mut rig, &mut e, TouchPhase::End, link + to, 0.016);
            rig.frame(&mut e, vec![]);
            assert_eq!(rig.opened.len(), usize::from(!scrolls), "after {first:?}, scrolls {scrolls}");
        }
    }
}

#[test]
fn a_tap_right_after_a_rolled_one_that_only_stopped_a_fling_opens_a_link() {
    let note: Vec<String> = (0..200).map(|i| format!("https://a.example/{i}")).collect();
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, &note.join("\n"), 0);
    let from = Pos2::new(300.0, 500.0);
    finger(&mut rig, &mut e, from, &roll(Vec2::new(0.0, -300.0), 4));
    let line = layout_of(&e).lines.iter().position(|v| v.top - e.scroll.pos > 250.0).expect("a line in view");
    let at = spot(&e, line, 3);
    assert!(e.scroll.pan.flinging(&rig.ctx), "no fling");
    touch(&mut rig, &mut e, TouchPhase::Start, at, 0.016);
    touch(&mut rig, &mut e, TouchPhase::Move, at + Vec2::new(8.0, 0.0), 0.016);
    touch(&mut rig, &mut e, TouchPhase::End, at + Vec2::new(8.0, 0.0), 0.016);
    assert!(rig.opened.is_empty(), "{:?}", rig.opened);
    let at = spot(&e, line, 3);
    touch(&mut rig, &mut e, TouchPhase::Start, at, 0.05);
    touch(&mut rig, &mut e, TouchPhase::End, at, 0.05);
    assert_eq!(rig.opened, [format!("https://a.example/{line}")]);
}

#[test]
fn the_hand_shows_over_a_cells_link_in_a_table_that_shows_its_source() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, NOTE, 3);
    assert!(layout_of(&e).lines[4].raw);
    let (link, plain) = (spot(&e, 4, 16), spot(&e, 4, 2));
    for (at, modifiers, icon) in [(link, CTRL, CursorIcon::PointingHand), (plain, CTRL, CursorIcon::Text), (link, NONE, CursorIcon::Text)] {
        rig.modifiers = modifiers;
        rig.frame(&mut e, vec![Event::PointerMoved(at)]);
        rig.frame(&mut e, vec![]);
        assert_eq!(rig.cursor, icon, "{at:?} {modifiers:?}");
    }
}

/// `[test](example.com)`: an address written without `https://` opens as a web page, by Ctrl+click
/// and by a tap, and a file's name next to the note still opens nothing.
#[test]
fn an_address_without_a_scheme_opens_by_ctrl_click_and_tap() {
    let note = "# test\n\n[test](example.com) and [plan](plan.md)\n\nfar";
    let far = 4;
    for touch in [false, true] {
        let mut rig = Rig::new();
        (rig.touch, rig.ctrl) = (touch, touch);
        let (mut e, _) = laid_out(&mut rig, note, far);
        let (on_test, on_plan) = (spot(&e, 2, 2), spot(&e, 2, 26));
        if touch {
            finger(&mut rig, &mut e, on_test, &roll(Vec2::new(0.0, 4.0), 4));
            finger(&mut rig, &mut e, on_plan, &[]);
        } else {
            click(&mut rig, &mut e, on_test, true);
            click(&mut rig, &mut e, on_plan, true);
        }
        assert_eq!(rig.opened, ["https://example.com"], "touch: {touch}");
    }
}

/// On a phone a link opens only by Ctrl+tap, as with a mouse: a plain tap on it places the caret
/// there, like a tap anywhere else.
#[test]
fn a_plain_tap_on_a_link_places_the_caret_and_opens_nothing() {
    for (line, col, _) in ON {
        let mut rig = Rig::new();
        rig.touch = true;
        let (mut e, _) = laid_out(&mut rig, NOTE, FAR);
        let at = spot(&e, line, col);
        finger(&mut rig, &mut e, at, &[]);
        assert!(rig.opened.is_empty(), "line {line}: {:?}", rig.opened);
        assert_eq!(e.caret().0, line, "the caret goes to the tapped line");
    }
}
