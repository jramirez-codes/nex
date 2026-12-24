//! Links in a note: what Ctrl+click and a finger's tap open, how an address looks, and what the
//! parser takes for one.

use egui::{Event, PointerButton, Pos2, TouchPhase, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::inline;
use crate::project_notes::editor::tests::rules::random::Rng;
use crate::project_notes::editor::tests::{CTRL, NONE, Rig, laid_out, layout_of};

const TEXT: &str = "https://a.example/b";
const BARE: &str = "https://a.example/c";
/// A link with a text, a bare one, and a last line for the caret.
const NOTE: &str = "see [text](https://a.example/b) here\nbare https://a.example/c here\nfar";
/// A column on each link's shown text, by line.
const ON: [(usize, usize, &str); 2] = [(0, 6, TEXT), (1, 9, BARE)];

/// Where the char at `col` of `line` is on screen.
fn spot(e: &Editor, line: usize, col: usize) -> Pos2 {
    let lay = layout_of(e);
    let r = lay.caret_rect(line, col);
    Pos2::new(lay.left + r.min.x + 2.0, r.center().y - e.scroll.pos)
}

fn ctrl_click(rig: &mut Rig, e: &mut Editor, at: Pos2) {
    rig.modifiers = CTRL;
    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: CTRL };
    for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
        rig.frame(e, events);
    }
    rig.modifiers = NONE;
}

/// A finger's tap, long enough after the last one not to be a double tap.
fn tap(rig: &mut Rig, e: &mut Editor, at: Pos2) {
    rig.time += 1.0;
    rig.touch(e, TouchPhase::Start, at);
    rig.touch(e, TouchPhase::End, at);
    rig.frame(e, vec![]);
}

#[test]
fn ctrl_click_opens_a_link_once_and_touches_nothing() {
    for (line, col, address) in ON {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, NOTE, 2);
        let at = spot(&e, line, col);
        ctrl_click(&mut rig, &mut e, at);
        assert_eq!(rig.opened, [address]);
        assert_eq!(e.caret(), (2, 0));
        assert_eq!(e.selection(), None);
        assert_eq!(e.text(), NOTE);
        assert!(!rig.edited);
    }
}

#[test]
fn a_plain_click_on_a_link_places_the_caret() {
    for (line, col, _) in ON {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, NOTE, 2);
        let at = spot(&e, line, col);
        rig.click(&mut e, at);
        assert!(rig.opened.is_empty(), "{:?}", rig.opened);
        assert_eq!(e.caret().0, line);
    }
}

#[test]
fn ctrl_click_beside_a_link_places_the_caret() {
    for (line, text) in NOTE.lines().take(2).enumerate() {
        for past_the_end in [false, true] {
            let mut rig = Rig::new();
            let (mut e, _) = laid_out(&mut rig, NOTE, 2);
            let at = if past_the_end { spot(&e, line, text.chars().count()) + Vec2::new(40.0, 0.0) } else { spot(&e, line, 1) };
            ctrl_click(&mut rig, &mut e, at);
            assert!(rig.opened.is_empty(), "{:?}", rig.opened);
            assert_eq!(e.caret().0, line, "past the end: {past_the_end}");
        }
    }
}

#[test]
fn ctrl_click_opens_a_shown_address() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, NOTE, 0);
    e.set_caret(0, 6);
    rig.frame(&mut e, vec![]);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t.contains("[text](https://a.example/b)")), "the source shows: {shown:?}");
    let at = spot(&e, 0, 20);
    ctrl_click(&mut rig, &mut e, at);
    assert_eq!(rig.opened, [TEXT]);
    assert_eq!(e.caret(), (0, 6));
    assert_eq!(e.selection(), None);
}

#[test]
fn ctrl_click_opens_nothing_in_code_or_for_a_file() {
    let cases = [
        ("```\nhttps://a.example/code\n```\nfar", 1, 3),
        ("see `https://a.example/code` here\nfar", 0, 9),
        ("see [x](file:///tmp/a) here\nfar", 0, 5),
    ];
    for (note, line, col) in cases {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, note, note.lines().count() - 1);
        let at = spot(&e, line, col);
        ctrl_click(&mut rig, &mut e, at);
        assert!(rig.opened.is_empty(), "{note:?} opened {:?}", rig.opened);
        assert_eq!(e.caret().0, line, "the click was on {note:?}");
    }
}

#[test]
fn a_tap_opens_a_link_once_and_leaves_the_caret() {
    for (line, col, address) in ON {
        let mut rig = Rig::new();
        rig.touch = true;
        // A phone's Ctrl, armed on its keyboard button: taps on links open them.
        rig.ctrl = true;
        let (mut e, _) = laid_out(&mut rig, NOTE, 2);
        let at = spot(&e, line, col);
        tap(&mut rig, &mut e, at);
        assert_eq!(rig.opened, [address]);
        assert_eq!(e.caret(), (2, 0));
        assert_eq!(e.selection(), None);
        assert_eq!(e.text(), NOTE);
    }
}

#[test]
fn a_quick_tap_on_a_link_after_one_elsewhere_opens_it_and_a_double_tap_opens_it_once() {
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, NOTE, 2);
    let (plain, link) = (spot(&e, 2, 1), spot(&e, 1, 9));
    for at in [plain, link, link] {
        rig.touch(&mut e, TouchPhase::Start, at);
        rig.touch(&mut e, TouchPhase::End, at);
    }
    rig.frame(&mut e, vec![]);
    assert_eq!(rig.opened, [BARE]);
    assert!(e.has_selection(), "the double tap took the word");
}

#[test]
fn a_tap_within_one_frame_opens_a_link() {
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, NOTE, 2);
    let pos = spot(&e, 1, 9);
    let touch = |phase| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos, force: None };
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
    let (down, up) = (touch(TouchPhase::Start), touch(TouchPhase::End));
    rig.frame(&mut e, vec![down, Event::PointerMoved(pos), button(true), up, button(false), Event::PointerGone]);
    rig.frame(&mut e, vec![]);
    assert_eq!(rig.opened, [BARE]);
    assert_eq!(e.caret(), (2, 0));
}

#[test]
fn a_tap_with_a_selection_in_sight_only_ends_it() {
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, NOTE, 2);
    e.select_line();
    rig.frame(&mut e, vec![]);
    let at = spot(&e, 1, 9);
    tap(&mut rig, &mut e, at);
    assert!(rig.opened.is_empty(), "{:?}", rig.opened);
    assert_eq!(e.selection(), None);
    // The next one opens it.
    let at = spot(&e, 1, 9);
    tap(&mut rig, &mut e, at);
    assert_eq!(rig.opened, [BARE]);
}

#[test]
fn the_hand_shows_over_a_link_while_ctrl_is_held_and_through_the_click() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, NOTE, 2);
    let at = spot(&e, 1, 9);
    let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: CTRL };
    rig.frame(&mut e, vec![Event::PointerMoved(at)]);
    assert_eq!(rig.cursor, egui::CursorIcon::Text);
    rig.modifiers = CTRL;
    for events in [vec![], vec![press(true)], vec![], vec![press(false)]] {
        rig.frame(&mut e, events);
        assert_eq!(rig.cursor, egui::CursorIcon::PointingHand);
    }
}

#[test]
fn a_tap_on_plain_text_places_the_caret() {
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let (mut e, _) = laid_out(&mut rig, NOTE, 2);
    let at = spot(&e, 1, 1);
    tap(&mut rig, &mut e, at);
    assert!(rig.opened.is_empty(), "{:?}", rig.opened);
    assert_eq!(e.caret().0, 1);
}

#[test]
fn a_long_press_on_a_link_opens_nothing() {
    for (line, col, _) in ON {
        let mut rig = Rig::new();
        rig.touch = true;
        // A phone's Ctrl, armed on its keyboard button: taps on links open them.
        rig.ctrl = true;
        let (mut e, _) = laid_out(&mut rig, NOTE, 2);
        let at = spot(&e, line, col);
        rig.touch(&mut e, TouchPhase::Start, at);
        for _ in 0..40 {
            rig.frame(&mut e, vec![]);
        }
        assert!(e.selection().is_some(), "it was a long press");
        rig.touch(&mut e, TouchPhase::End, at);
        rig.frame(&mut e, vec![]);
        assert!(rig.opened.is_empty(), "{:?}", rig.opened);
    }
}

#[test]
fn a_drag_from_a_link_opens_nothing() {
    for (line, col, _) in ON {
        let mut rig = Rig::new();
        rig.touch = true;
        // A phone's Ctrl, armed on its keyboard button: taps on links open them.
        rig.ctrl = true;
        let (mut e, _) = laid_out(&mut rig, NOTE, 2);
        let from = spot(&e, line, col);
        let to = from + Vec2::new(60.0, 120.0);
        rig.touch(&mut e, TouchPhase::Start, from);
        for k in 1..=4 {
            rig.touch(&mut e, TouchPhase::Move, from + (to - from) * (k as f32 / 4.0));
        }
        rig.touch(&mut e, TouchPhase::End, to);
        rig.frame(&mut e, vec![]);
        assert!(rig.opened.is_empty(), "{:?}", rig.opened);
    }
}

#[test]
fn a_tap_that_stops_a_fling_opens_nothing() {
    let note: Vec<String> = (0..200).map(|i| format!("https://a.example/{i}")).collect();
    let mut rig = Rig::new();
    rig.touch = true;
    // A phone's Ctrl, armed on its keyboard button: taps on links open them.
    rig.ctrl = true;
    let mut e = Editor::new(&note.join("\n"));
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (from, to) = (Pos2::new(300.0, 500.0), Pos2::new(300.0, 200.0));
    rig.touch(&mut e, TouchPhase::Start, from);
    for k in 1..=4 {
        rig.touch(&mut e, TouchPhase::Move, from + (to - from) * (k as f32 / 4.0));
    }
    rig.touch(&mut e, TouchPhase::End, to);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let line = lay.lines.iter().position(|v| v.top - e.scroll.pos > 250.0).expect("a line in view");
    let at = spot(&e, line, 3);
    assert!(e.link_under(Vec2::new(at.x - lay.left, at.y + e.scroll.pos)).is_some(), "the tap is on a link");
    assert!(e.scroll.pan.flinging(&rig.ctx), "no fling");
    rig.touch(&mut e, TouchPhase::Start, at);
    rig.touch(&mut e, TouchPhase::End, at);
    rig.frame(&mut e, vec![]);
    assert!(rig.opened.is_empty(), "{:?}", rig.opened);
    // Still again, a tap there does open.
    assert!(!e.scroll.pan.flinging(&rig.ctx));
    let at = spot(&e, line, 3);
    tap(&mut rig, &mut e, at);
    assert_eq!(rig.opened, [format!("https://a.example/{line}")]);
}

#[test]
fn a_wrapped_link_opens_whole_from_its_last_row() {
    let address = "https://a.example/a/long/path/that/goes/on/and/on/and/on/over/more/rows/than/one";
    let mut rig = Rig::new();
    rig.width = 260.0;
    let (mut e, _) = laid_out(&mut rig, &format!("go {address} end\nfar"), 1);
    let (first_row, at) = (spot(&e, 0, 3), spot(&e, 0, 3 + address.len() - 1));
    assert!(at.y > first_row.y + 1.0, "it wraps: {first_row:?} {at:?}");
    ctrl_click(&mut rig, &mut e, at);
    assert_eq!(rig.opened, [address]);
}

#[test]
fn a_bare_address_takes_the_accent_and_code_does_not() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "x https://a.example/c `https://a.example/d` y\nfar", 1);
    let job = &layout_of(&e).lines[0].galley.as_ref().expect("drawn").job;
    let colors = |address: &str| -> Vec<egui::Color32> {
        let from = job.text.find(address).expect("shown");
        let holds = |s: &&egui::text::LayoutSection| s.byte_range.start < from + address.len() && s.byte_range.end > from;
        job.sections.iter().filter(holds).map(|s| s.format.color).collect()
    };
    let accent = rig.theme.accent;
    let (bare, code) = (colors(BARE), colors("https://a.example/d"));
    assert!(!bare.is_empty() && bare.iter().all(|c| *c == accent), "{bare:?}");
    assert!(!code.is_empty() && code.iter().all(|c| *c != accent), "{code:?}");
}

#[test]
fn random_lines_give_sound_links() {
    const PIECES: [&str; 17] =
        ["a ", "https://", "https://a.example/x", "HTTPS://", "[", "]", "(", ")", "](", "**", "_", "`", "~~", "->", ".", "é", " "];
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let (mut bare, mut bracketed, mut code) = (0, 0, 0);
    for _ in 0..20_000 {
        let line: String = (0..r.below(14)).map(|_| r.pick(&PIECES)).collect();
        let chars: Vec<char> = line.chars().collect();
        let mut end = 0;
        for s in inline::spans(&line) {
            assert!(s.src.start >= end && s.src.start < s.src.end && s.src.end <= chars.len(), "{line:?}: span at {:?}", s.src);
            end = s.src.end;
            code += usize::from(s.code);
            let Some((a, b)) = s.link else { continue };
            assert!(a <= b && b <= chars.len(), "{line:?}: link {a}..{b}");
            // Code can be a link's text, but an address in code is none.
            assert!(!s.code || a >= s.src.end, "{line:?}: a link in code");
            // The range of `[text](address)` doesn't hold the text.
            if a > s.src.start || s.src.end > b {
                bracketed += 1;
                continue;
            }
            bare += 1;
            let address: String = chars[a..b].iter().collect();
            assert!(address.to_ascii_lowercase().starts_with("https://"), "{line:?}: {address:?}");
            assert!(!address.contains(char::is_whitespace), "{line:?}: {address:?}");
        }
    }
    // The lines do make each kind.
    assert!(bare > 100 && bracketed > 100 && code > 100, "{bare} bare, {bracketed} bracketed, {code} code");
}
