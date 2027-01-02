//! Talking through the floating keyboard button: a hold starts it, letting go leaves it
//! listening, and a tap stops it. Every finger lifts as on a phone: the release and
//! `PointerGone` in one frame.

use egui::{Event, Pos2, TouchPhase, Vec2};

use super::keyboard_button::{phone, sent, wait};
use crate::app::actions::Action;
use crate::app::chrome::keyboard_button::TALK_TAIL;
use crate::app::input::press::DOUBLE_TAP;
use crate::app::tests::{STEP, TestApp, btn};
use crate::pane::Axis;

/// Longer than it takes a still press to turn to talking.
const HOLD: f64 = 0.6;

/// [`phone`], with a host to talk through that can record.
fn talker() -> TestApp {
    let mut s = phone();
    s.app.ssh.mics.pretend_ready = Some(true);
    wait(&mut s, 0.1);
    sent(&mut s.app);
    s
}

fn button(s: &TestApp) -> Pos2 {
    s.app.chrome.keyboard_button.rect.unwrap().center()
}

fn listening(s: &TestApp) -> bool {
    s.app.chrome.keyboard_button.listening()
}

fn press(s: &mut TestApp) {
    let c = button(s);
    s.frame(vec![Event::PointerMoved(c), btn(c, true)]);
}

fn lift(s: &mut TestApp) {
    let c = button(s);
    s.frame(vec![btn(c, false), Event::PointerGone]);
}

/// The system takes the touch: no release.
fn take(s: &mut TestApp) {
    s.frame(vec![Event::PointerGone]);
}

fn tap(s: &mut TestApp) {
    press(s);
    lift(s);
}

fn hold(s: &mut TestApp) {
    press(s);
    wait(s, HOLD);
    lift(s);
}

fn taken_hold(s: &mut TestApp) {
    press(s);
    wait(s, HOLD);
    take(s);
}

fn drag(s: &mut TestApp) {
    let to = button(s) + Vec2::new(40.0, 0.0);
    press(s);
    s.frame(vec![Event::PointerMoved(to)]);
    wait(s, 0.2);
    s.frame(vec![btn(to, false), Event::PointerGone]);
}

fn leave_and_return(s: &mut TestApp) {
    s.frame(vec![Event::WindowFocused(false)]);
    s.frame(vec![Event::WindowFocused(true)]);
}

/// What the terminal is sent over the next `secs`.
fn sent_over(s: &mut TestApp, secs: f64) -> Vec<u8> {
    sent(&mut s.app);
    wait(s, secs);
    sent(&mut s.app)
}

fn only_spaces(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.iter().all(|&b| b == b' ')
}

/// Talking was just stopped: the spaces trail off and end.
fn assert_stops(s: &mut TestApp) {
    assert!(!listening(s));
    wait(s, TALK_TAIL + 2.0 * STEP);
    let after = sent_over(s, 1.0);
    assert!(after.is_empty(), "still sending: {after:?}");
}

#[test]
fn letting_go_after_a_hold_keeps_listening() {
    let mut s = talker();
    hold(&mut s);
    assert!(listening(&s));
    wait(&mut s, 3.0);
    let later = sent_over(&mut s, 0.5);
    assert!(only_spaces(&later), "{later:?}");
    assert!(listening(&s));
}

#[test]
fn a_tap_stops_it_and_leaves_the_keyboard() {
    let mut s = talker();
    hold(&mut s);
    wait(&mut s, 1.0);
    tap(&mut s);
    let tail = sent_over(&mut s, TALK_TAIL / 2.0);
    assert!(only_spaces(&tail), "the last words get through: {tail:?}");
    assert_stops(&mut s);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(!s.app.chrome.keyboard_button.hidden);
}

#[test]
fn a_double_tap_to_stop_arms_no_ctrl_and_moves_no_keyboard() {
    let mut s = talker();
    hold(&mut s);
    tap(&mut s);
    tap(&mut s);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed);
    assert_stops(&mut s);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed);
    assert!(!s.app.chrome.keyboard_button.hidden);
}

#[test]
fn a_long_press_while_listening_stops_on_lift() {
    let mut s = talker();
    hold(&mut s);
    press(&mut s);
    wait(&mut s, HOLD);
    assert!(listening(&s), "not before the finger lifts");
    lift(&mut s);
    assert_stops(&mut s);
}

#[test]
fn a_hold_begun_in_the_tail_starts_again() {
    let mut s = talker();
    hold(&mut s);
    tap(&mut s);
    hold(&mut s);
    assert!(listening(&s));
    assert!(only_spaces(&sent_over(&mut s, 1.0)));
}

#[test]
fn a_drag_while_listening_sends_no_arrows_and_stops_on_lift() {
    let mut s = talker();
    hold(&mut s);
    sent(&mut s.app);
    drag(&mut s);
    let during = sent(&mut s.app);
    assert!(only_spaces(&during), "{during:?}");
    assert_stops(&mut s);
    assert!(!s.app.chrome.keyboard_button.hidden);
}

#[test]
fn a_touch_the_system_takes_stops_nothing() {
    let mut s = talker();
    // During the hold that starts it.
    taken_hold(&mut s);
    assert!(listening(&s));
    assert!(only_spaces(&sent_over(&mut s, 1.0)));
    // During a press while listening.
    press(&mut s);
    take(&mut s);
    assert!(listening(&s));
    assert!(only_spaces(&sent_over(&mut s, 1.0)));
}

#[test]
fn spaces_wait_for_the_share_and_end_with_it() {
    let mut s = talker();
    s.app.ssh.mics.pretend_ready = Some(false);
    hold(&mut s);
    assert!(listening(&s));
    assert!(sent_over(&mut s, 1.0).is_empty(), "the host can't record yet");
    s.app.ssh.mics.pretend_ready = Some(true);
    assert!(only_spaces(&sent_over(&mut s, 0.5)));
    s.app.ssh.mics.pretend_ready = None;
    wait(&mut s, 0.1);
    assert!(!listening(&s));
    assert!(sent_over(&mut s, 0.5).is_empty());
}

#[test]
fn leaving_nex_ends_it_for_good() {
    let mut s = talker();
    hold(&mut s);
    s.frame(vec![Event::WindowFocused(false)]);
    assert!(!listening(&s));
    s.frame(vec![Event::WindowFocused(true)]);
    assert!(sent_over(&mut s, 1.0).is_empty());
    assert!(!listening(&s));
}

/// iOS says it suspends nex, and may say nothing of the focus.
#[test]
fn being_suspended_ends_it_for_good() {
    let mut s = talker();
    hold(&mut s);
    crate::platform::note_suspended();
    assert!(sent_over(&mut s, 1.0).is_empty());
    assert!(!listening(&s));
    // Once: the next hold talks as usual.
    hold(&mut s);
    assert!(only_spaces(&sent_over(&mut s, 1.0)));
}

#[test]
fn a_press_cut_off_by_being_suspended_never_starts_it() {
    let mut s = talker();
    press(&mut s);
    crate::platform::note_suspended();
    assert!(sent_over(&mut s, HOLD + 0.5).is_empty());
    assert!(!listening(&s));
}

#[test]
fn the_screen_stays_on_only_while_it_talks() {
    let mut s = talker();
    assert!(!s.app.chrome.keyboard_button.keeps_screen_on());
    hold(&mut s);
    assert!(s.app.chrome.keyboard_button.keeps_screen_on());
    tap(&mut s);
    assert_stops(&mut s);
    assert!(!s.app.chrome.keyboard_button.keeps_screen_on());
}

#[test]
fn closing_the_last_pane_ends_it_on_the_connect_screen() {
    let mut s = talker();
    // A thin client, as the phones are: with nothing open it shows the connect screen.
    s.app.connect.active = true;
    hold(&mut s);
    s.act(Action::ClosePane(0));
    wait(&mut s, 0.1);
    assert!(s.app.tabs.is_empty(), "on the connect screen");
    assert!(!listening(&s));
    assert!(!s.app.chrome.keyboard_button.keeps_screen_on());
}

#[test]
fn a_pinch_on_the_terminal_leaves_it_listening() {
    let mut s = talker();
    hold(&mut s);
    let p = s.app.frame.term_rects[0].1.center();
    let q = p + Vec2::new(60.0, 60.0);
    s.touch(0, TouchPhase::Start, p);
    s.touch(1, TouchPhase::Start, q);
    s.touch(1, TouchPhase::Move, q + Vec2::new(4.0, 4.0));
    assert!(s.app.input.mouse.pinching());
    let during = sent_over(&mut s, 0.5);
    assert!(only_spaces(&during), "{during:?}");
    s.touch(1, TouchPhase::End, q);
    s.touch(0, TouchPhase::End, p);
    wait(&mut s, 0.1);
    assert!(listening(&s));
    assert!(only_spaces(&sent_over(&mut s, 0.5)));
    // And a tap still stops it.
    tap(&mut s);
    assert_stops(&mut s);
}

#[test]
fn dragging_the_pane_by_its_header_leaves_it_listening() {
    let mut s = talker();
    // A tab's only pane can't be dragged. The stand-in `phone` ran is gone by now: the new pane
    // gets a shell.
    s.app.cfg.command = None;
    s.act(Action::Split(Axis::Vertical));
    wait(&mut s, 1.0);
    hold(&mut s);
    let from = s.header(s.app.focused_pane().unwrap());
    let to = from + Vec2::new(0.0, 200.0);
    s.grab(from, to);
    assert!(s.app.input.pane_drag.is_some());
    assert!(only_spaces(&sent_over(&mut s, 0.5)));
    s.release(to);
    assert!(listening(&s));
}

#[test]
fn focusing_another_pane_ends_it() {
    let mut s = talker();
    hold(&mut s);
    let first = s.app.focused_pane();
    // The stand-in `phone` ran is gone by now: the new pane gets a shell.
    s.app.cfg.command = None;
    s.act(Action::Split(Axis::Horizontal));
    assert_ne!(s.app.focused_pane(), first);
    assert!(!listening(&s));
}

#[test]
fn after_stopping_a_tap_moves_the_keyboard_as_usual() {
    let mut s = talker();
    hold(&mut s);
    tap(&mut s);
    wait(&mut s, 0.5);
    tap(&mut s);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(s.app.chrome.keyboard_button.hidden);
    tap(&mut s);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(!s.app.chrome.keyboard_button.hidden);
}

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

#[derive(Clone, Copy, Debug)]
enum Step {
    Tap,
    Hold,
    TakenHold,
    Drag,
    LeaveAndReturn,
    Wait,
}

const STEPS: [Step; 6] = [Step::Tap, Step::Hold, Step::TakenHold, Step::Drag, Step::LeaveAndReturn, Step::Wait];

/// What the button should be doing.
#[derive(Default)]
struct Model {
    live: bool,
    hidden: bool,
}

impl Model {
    fn apply(&mut self, step: Step) {
        match (self.live, step) {
            (true, Step::Tap | Step::Hold | Step::Drag | Step::LeaveAndReturn) => self.live = false,
            (false, Step::Tap) => self.hidden = !self.hidden,
            (false, Step::Hold | Step::TakenHold) => self.live = true,
            (true, Step::TakenHold | Step::Wait) | (false, Step::Drag | Step::LeaveAndReturn | Step::Wait) => {}
        }
    }
}

// Forty seeds, split so they run side by side.
#[test]
fn any_run_of_touches_leaves_it_as_the_model_says_1() {
    run_seeds(1..=10);
}

#[test]
fn any_run_of_touches_leaves_it_as_the_model_says_2() {
    run_seeds(11..=20);
}

#[test]
fn any_run_of_touches_leaves_it_as_the_model_says_3() {
    run_seeds(21..=30);
}

#[test]
fn any_run_of_touches_leaves_it_as_the_model_says_4() {
    run_seeds(31..=40);
}

fn run_seeds(seeds: std::ops::RangeInclusive<u64>) {
    for seed in seeds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut s = talker();
        let mut model = Model::default();
        for n in 0..25 {
            let step = STEPS[rng.below(STEPS.len())];
            match step {
                Step::Tap => tap(&mut s),
                Step::Hold => hold(&mut s),
                Step::TakenHold => taken_hold(&mut s),
                Step::Drag => drag(&mut s),
                Step::LeaveAndReturn => leave_and_return(&mut s),
                Step::Wait => {
                    wait(&mut s, 1.0);
                }
            }
            model.apply(step);
            wait(&mut s, 0.5);
            let bytes = sent_over(&mut s, 0.2);
            let at = format!("seed {seed}, step {n}: {step:?}");
            let kb = &s.app.chrome.keyboard_button;
            assert_eq!(kb.listening(), model.live, "listening, {at}");
            assert_eq!(kb.hidden, model.hidden, "hidden, {at}");
            assert!(!kb.ctrl_armed, "Ctrl armed, {at}");
            assert!(!kb.pressed(), "a press left, {at}");
            assert_eq!(!bytes.is_empty(), model.live, "sent {bytes:?}, {at}");
            assert!(bytes.iter().all(|&b| b == b' '), "sent {bytes:?}, {at}");
        }
    }
}
