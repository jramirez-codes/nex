//! The keyboard button's gesture model: telling a tap, a double-tap, a joystick drag, a spin
//! and a hold to talk apart, as plain functions of time and the finger's offset.

use std::f32::consts::{PI, TAU};

use egui::{Key, Vec2};

use crate::app::input::press::{DOUBLE_TAP, HOLD_TO_TALK};

/// How far a finger moves before a press becomes the joystick.
pub(super) const DEAD_ZONE: f32 = 10.0;
/// Holding the joystick: the first repeat comes after [`FIRST_REPEAT`](crate::app::input::press::FIRST_REPEAT), then every this
/// often, from just past the dead zone to pushed all the way.
const REPEAT_SLOW: f64 = 0.12;
const REPEAT_FAST: f64 = 0.04;
/// How far from the center the repeats are at their fastest.
const FULL_PUSH: f32 = 60.0;
/// The knob follows the finger this far, then gives way less and less, up to `MAX_TRAVEL`.
const FREE_TRAVEL: f32 = 24.0;
const MAX_TRAVEL: f32 = 34.0;
/// How long the knob takes to spring back once let go.
pub(super) const SPRING_TIME: f64 = 0.45;
/// While talking, a space goes to the terminal this often: faster than a held key repeats,
/// which is what Claude Code listens for.
pub(super) const SPACE_REPEAT: f64 = 0.03;
/// Spaces go on this long after talking is stopped: the share sends audio 0.2 s late
/// (`remote::mic`'s `LEAD`), and recording stops when the spaces do.
pub(in crate::app) const TALK_TAIL: f64 = 0.35;
/// Turned this far round in one go, the joystick is being spun (for Esc), not pointed: its
/// arrows stop. More than a half turn, so swinging from one side to the other still moves.
pub(super) const SPIN_QUIET: f32 = 200.0 * PI / 180.0;
/// A direction's first arrow waits until the finger has pointed that way this long, turning
/// less than [`SETTLE_TURN`]: a finger going round never does, so a spin sends no arrows.
pub(in crate::app) const SETTLE: f64 = 0.12;
const SETTLE_TURN: f32 = 25.0 * PI / 180.0;

/// Hold-to-talk sending spaces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Talk {
    /// When the next space is due.
    next: f64,
    /// Stopped: spaces end at this time.
    pub(super) until: Option<f64>,
}

impl Talk {
    pub(super) fn new(now: f64) -> Self {
        Self { next: now, until: None }
    }

    /// Stopped at `now`: the tail starts.
    pub(super) fn release(&mut self, now: f64) {
        self.until.get_or_insert(now + TALK_TAIL);
    }

    /// One frame at `now`, with the host able to record (`ready`) or not yet: whether to send
    /// a space (at most one a frame), and when to look again (`None`: talking is over).
    pub(super) fn tick(&mut self, now: f64, ready: bool) -> (bool, Option<f64>) {
        if self.until.is_some_and(|until| now >= until) {
            return (false, None);
        }
        let send = ready && now >= self.next;
        if send {
            self.next = now + SPACE_REPEAT;
        }
        // Not ready yet: the share's events repaint, but look again soon anyway.
        let wake = if ready { self.next } else { now + SPACE_REPEAT };
        (send, Some(self.until.map_or(wake, |until| wake.min(until))))
    }
}

/// A press that went down at `down_at` and hasn't moved past the dead zone (`still`), and
/// isn't talking yet, starts talking at `now`.
pub(super) fn hold_turns_to_talk(down_at: f64, still: bool, now: f64) -> bool {
    still && now - down_at >= HOLD_TO_TALK
}

/// What a finger lifting off the button means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Lift {
    /// The end of a joystick drag.
    Stick,
    /// The end of the hold that started it: it goes on listening.
    Talk,
    /// A press that began while it was listening: it stops.
    StopTalk,
    /// The second tap of a double-tap.
    DoubleTap,
    /// A tap (acted on once no second one follows).
    Tap,
}

/// The press lifting at `now` was a joystick (`stick`), one that stops talking (`stops`), a
/// hold to talk (`talking`), or a plain press; `pending_tap` is when the tap before it
/// lifted, if it's still waiting.
pub(super) fn lift(stick: bool, talking: bool, stops: bool, pending_tap: Option<f64>, now: f64) -> Lift {
    if stick {
        Lift::Stick
    } else if stops {
        Lift::StopTalk
    } else if talking {
        Lift::Talk
    } else if pending_tap.is_some_and(|at| now - at < DOUBLE_TAP) {
        Lift::DoubleTap
    } else {
        Lift::Tap
    }
}

/// Whether the tap waiting since `pending_tap` acts at `now`: no second tap came in time.
pub(super) fn tap_due(pending_tap: Option<f64>, now: f64) -> bool {
    pending_tap.is_some_and(|at| now - at >= DOUBLE_TAP)
}

/// Whether the joystick's finger has settled on a direction, for its first arrow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Settle {
    pub(super) dir: Key,
    /// The finger's angle when it started settling.
    angle: f32,
    /// When it started settling.
    pub(super) since: f64,
    /// It settled and the first arrow went: it repeats from here, however the finger turns
    /// while it points the same way.
    pub(super) held: bool,
}

impl Settle {
    /// The finger is at `offset` (past the dead zone) at `now`, starting to settle.
    pub(super) fn new(offset: Vec2, now: f64) -> Self {
        Self { dir: direction(offset), angle: offset.y.atan2(offset.x), since: now, held: false }
    }

    /// The finger moved to `offset` at `now`: pointing somewhere new, or (before it settled)
    /// turning past [`SETTLE_TURN`], starts it over.
    pub(super) fn moved(&mut self, offset: Vec2, now: f64) {
        let turned = ((offset.y.atan2(offset.x) - self.angle + PI).rem_euclid(TAU) - PI).abs();
        if direction(offset) != self.dir || (!self.held && turned > SETTLE_TURN) {
            *self = Self::new(offset, now);
        }
    }

    /// Whether the first arrow goes at `now` (once: it's held after).
    pub(super) fn due(&mut self, now: f64) -> bool {
        let due = !self.held && now - self.since >= SETTLE;
        self.held |= due;
        due
    }
}

/// Lifting a joystick drag that `sent` keys or not, having turned at most `turned` round the
/// center, pointing to `dir`: the arrow it sends. A quick flick that never settled and
/// didn't turn is a nudge, one arrow; anything else sent what it meant already.
pub(super) fn nudge(sent: bool, turned: f32, dir: Option<Key>) -> Option<Key> {
    dir.filter(|_| !sent && turned <= SETTLE_TURN)
}

/// How far a joystick drag has gone round the center, to send Esc for each full circle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Spin {
    /// The finger's angle last time, `None` inside the dead zone.
    last: Option<f32>,
    /// The turning since the last full circle (or since leaving the dead zone), signed:
    /// turning back undoes it.
    turned: f32,
    /// It turned past [`SPIN_QUIET`] (or a full circle): no arrows until it comes back to
    /// the center.
    pub(super) spinning: bool,
    /// The most it has turned either way (a full circle counts in full), for telling a nudge.
    pub(super) most: f32,
}

impl Spin {
    /// The finger moved to `offset` from the center: whether that finished a full circle.
    /// Inside the dead zone, the spin starts over.
    pub(super) fn turn(&mut self, offset: Vec2) -> bool {
        if offset.length() <= DEAD_ZONE {
            *self = Self::default();
            return false;
        }
        let angle = offset.y.atan2(offset.x);
        if let Some(last) = self.last.replace(angle) {
            // The short way round from last time.
            self.turned += (angle - last + PI).rem_euclid(TAU) - PI;
        }
        self.most = self.most.max(self.turned.abs());
        if self.turned.abs() >= SPIN_QUIET {
            self.spinning = true;
        }
        // A hair under a full turn counts: the steps of an exact one can add up just short.
        if self.turned.abs() >= TAU - 1e-3 {
            self.turned -= TAU.copysign(self.turned);
            return true;
        }
        false
    }
}

/// The arrow `offset` points to, along its longer axis.
pub(super) fn direction(offset: Vec2) -> Key {
    if offset.x.abs() >= offset.y.abs() {
        if offset.x > 0.0 { Key::ArrowRight } else { Key::ArrowLeft }
    } else if offset.y > 0.0 {
        Key::ArrowDown
    } else {
        Key::ArrowUp
    }
}

pub(super) fn unit(dir: Key) -> Vec2 {
    match dir {
        Key::ArrowRight => Vec2::X,
        Key::ArrowLeft => -Vec2::X,
        Key::ArrowDown => Vec2::Y,
        _ => -Vec2::Y,
    }
}

/// How often the arrow repeats with the finger `distance` from the center.
pub(super) fn repeat_interval(distance: f32) -> f64 {
    let t = ((distance - DEAD_ZONE) / (FULL_PUSH - DEAD_ZONE)).clamp(0.0, 1.0) as f64;
    REPEAT_SLOW + (REPEAT_FAST - REPEAT_SLOW) * t
}

/// Where the knob sits for a finger `offset` from where it went down: with it at first, then
/// rubber-banding (as iOS lists do past their ends), never past `MAX_TRAVEL`.
pub(super) fn knob_travel(offset: Vec2) -> Vec2 {
    let d = offset.length();
    if d <= FREE_TRAVEL {
        return offset;
    }
    let give = MAX_TRAVEL - FREE_TRAVEL;
    let extra = give * (1.0 - (-(d - FREE_TRAVEL) / (give * 2.5)).exp());
    offset * ((FREE_TRAVEL + extra) / d)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spin `turns` times round the center (negative: the other way) in `steps` moves a
    /// turn, from pointing right; how many full circles it counted.
    fn spin(s: &mut Spin, turns: f32, steps: usize) -> usize {
        let n = (turns.abs() * steps as f32).round() as usize;
        (0..=n).filter(|&i| s.turn(Vec2::angled(TAU * turns.signum() * i as f32 / steps as f32) * 30.0)).count()
    }

    #[test]
    fn a_full_circle_either_way_is_one_esc() {
        for way in [1.0, -1.0] {
            let mut s = Spin::default();
            assert_eq!(spin(&mut s, 0.95 * way, 36), 0, "not quite round");
            assert!(s.spinning, "most of the way round: the arrows stop");
            let mut s = Spin::default();
            assert_eq!(spin(&mut s, way, 36), 1);
            let mut s = Spin::default();
            assert_eq!(spin(&mut s, 2.5 * way, 36), 2, "once a turn");
            // Coarse moves (a slow frame) still count, the short way round each time.
            let mut s = Spin::default();
            assert_eq!(spin(&mut s, way, 5), 1);
        }
    }

    #[test]
    fn pointing_and_swinging_isnt_spinning() {
        let mut s = Spin::default();
        // Right, then swung round to the left and back: half a turn each way.
        assert_eq!(spin(&mut s, 0.5, 36), 0);
        assert!(!s.spinning, "a half-turn swing still sends its arrows");
        for i in (0..=18).rev() {
            assert!(!s.turn(Vec2::angled(PI * i as f32 / 18.0) * 30.0));
        }
        assert!(s.turned.abs() < 1e-3, "turning back undoes it: {}", s.turned);
        // Wobbling back and forth never adds up to a circle.
        for i in 0..200 {
            let a = if i % 2 == 0 { 0.6 } else { -0.6 };
            assert!(!s.turn(Vec2::angled(a) * 30.0));
        }
        assert!(!s.spinning);
    }

    #[test]
    fn back_to_the_center_starts_the_spin_over() {
        let mut s = Spin::default();
        assert_eq!(spin(&mut s, 0.75, 36), 0);
        assert!(s.spinning);
        assert!(!s.turn(Vec2::new(3.0, 2.0)), "in the dead zone");
        assert_eq!(s, Spin::default(), "and the arrows come back");
        assert_eq!(spin(&mut s, 0.75, 36), 0, "three quarters again isn't a circle");
    }

    #[test]
    fn the_first_arrow_waits_for_the_finger_to_settle() {
        let right = Vec2::new(30.0, 0.0);
        let mut s = Settle::new(right, 1.0);
        assert!(!s.due(1.0 + SETTLE / 2.0), "not yet");
        // Wavering a little, still pointing right: it goes on settling.
        s.moved(Vec2::angled(SETTLE_TURN * 0.8) * 30.0, 1.0 + SETTLE / 2.0);
        assert!(s.due(1.0 + SETTLE), "settled: the first arrow");
        assert!(!s.due(1.0 + SETTLE * 3.0), "once: repeats take over");
        // Held, turning within right doesn't stop it.
        s.moved(Vec2::angled(-0.6) * 30.0, 2.0);
        assert!(s.held);

        // Turning past the threshold starts it over, even still pointing right.
        let mut s = Settle::new(right, 0.0);
        s.moved(Vec2::angled(SETTLE_TURN * 1.2) * 30.0, 0.1);
        assert!(!s.due(SETTLE), "started over at 0.1");
        assert!(s.due(0.1 + SETTLE));
        // Pointing somewhere new starts it over, and that arrow waits too.
        s.moved(Vec2::new(0.0, 30.0), 0.5);
        assert_eq!(s.dir, Key::ArrowDown);
        assert!(!s.held && !s.due(0.5 + SETTLE / 2.0));
        assert!(s.due(0.5 + SETTLE));

        // Going round, the finger never settles: 10° a frame.
        let mut s = Settle::new(right, 0.0);
        for i in 1..=72 {
            let now = i as f64 * 0.016;
            s.moved(Vec2::angled(TAU * i as f32 / 36.0) * 30.0, now);
            assert!(!s.due(now), "frame {i}");
        }
    }

    #[test]
    fn a_flick_that_never_settled_is_a_nudge() {
        assert_eq!(nudge(false, 0.1, Some(Key::ArrowLeft)), Some(Key::ArrowLeft));
        assert_eq!(nudge(true, 0.1, Some(Key::ArrowLeft)), None, "it sent its arrows already");
        assert_eq!(nudge(false, 0.1, None), None, "back in the center");
        assert_eq!(nudge(false, PI, Some(Key::ArrowLeft)), None, "it turned: a spin, not a flick");
        // A spin that ended in the center and went out again still turned.
        let mut s = Spin::default();
        spin(&mut s, 1.0, 36);
        assert!(s.most >= TAU - 1e-3);
    }

    #[test]
    fn a_still_press_talks_only_after_the_hold() {
        assert!(!hold_turns_to_talk(0.0, true, DOUBLE_TAP), "a tap lifts before a hold talks");
        assert!(!hold_turns_to_talk(2.0, true, 2.0 + HOLD_TO_TALK - 0.01));
        assert!(hold_turns_to_talk(0.0, true, HOLD_TO_TALK));
        assert!(hold_turns_to_talk(2.0, true, 2.0 + HOLD_TO_TALK + 0.01));
        // A drag (past the dead zone) never talks, however long it's held.
        assert!(!hold_turns_to_talk(1.0, false, 5.0));
    }

    #[test]
    fn lifting_tells_taps_double_taps_drags_and_talk_apart() {
        assert_eq!(lift(false, false, false, None, 1.0), Lift::Tap);
        assert_eq!(lift(false, false, false, Some(1.0), 1.0 + DOUBLE_TAP / 2.0), Lift::DoubleTap);
        assert_eq!(lift(false, false, false, Some(1.0), 1.0 + DOUBLE_TAP), Lift::Tap);
        assert_eq!(lift(true, false, false, Some(1.0), 1.1), Lift::Stick);
        // The release of the hold that started talking is never a tap, even right after one.
        assert_eq!(lift(false, true, false, Some(1.0), 1.1), Lift::Talk);
        assert_eq!(lift(false, true, false, None, 9.0), Lift::Talk);
        // A press that stops talking beats `talking` and a waiting tap. A stick still wins.
        assert_eq!(lift(false, true, true, None, 9.0), Lift::StopTalk);
        assert_eq!(lift(false, false, true, Some(1.0), 1.1), Lift::StopTalk);
        assert_eq!(lift(true, false, true, None, 9.0), Lift::Stick);
    }

    #[test]
    fn a_tap_waits_out_the_double_tap_window() {
        assert!(!tap_due(None, 9.0), "nothing waiting");
        assert!(!tap_due(Some(1.0), 1.0));
        assert!(!tap_due(Some(1.0), 1.0 + DOUBLE_TAP - 0.01), "a second tap could still come");
        assert!(tap_due(Some(1.0), 1.0 + DOUBLE_TAP));
    }

    /// Lifts of plain taps at `times`, as `release` and the frame after it see them: what each
    /// was, and how many single taps acted (the keyboard moved) by `end`.
    fn taps(times: &[f64], end: f64) -> (Vec<Lift>, usize) {
        let (mut pending, mut acted, mut lifts) = (None, 0, vec![]);
        for &now in times {
            if tap_due(pending, now) {
                pending = None;
                acted += 1;
            }
            let l = lift(false, false, false, pending, now);
            pending = if l == Lift::Tap { Some(now) } else { None };
            lifts.push(l);
        }
        if tap_due(pending, end) {
            acted += 1;
        }
        (lifts, acted)
    }

    #[test]
    fn a_double_tap_is_never_a_tap() {
        // Both halves of a double-tap: Ctrl, and the keyboard doesn't move.
        assert_eq!(taps(&[1.0, 1.1], 5.0), (vec![Lift::Tap, Lift::DoubleTap], 0));
        // A lone tap acts once the window has gone by.
        assert_eq!(taps(&[1.0], 1.0 + DOUBLE_TAP / 2.0).1, 0, "not yet");
        assert_eq!(taps(&[1.0], 5.0).1, 1);
        // Two taps too far apart are two taps.
        assert_eq!(taps(&[1.0, 1.0 + DOUBLE_TAP + 0.01], 5.0), (vec![Lift::Tap, Lift::Tap], 2));
        // A third quick tap after a double-tap starts over: it's a tap of its own.
        assert_eq!(taps(&[1.0, 1.1, 1.2], 5.0), (vec![Lift::Tap, Lift::DoubleTap, Lift::Tap], 1));
        // Two double-taps (arm, then disarm) never move the keyboard.
        assert_eq!(taps(&[1.0, 1.1, 2.0, 2.1], 5.0).1, 0);
    }

    /// Run `talk` frame by frame (`frame` apart) from `from` to `to`; the times spaces went.
    fn run(talk: &mut Option<Talk>, from: f64, to: f64, frame: f64, ready: bool) -> Vec<f64> {
        let mut sent = Vec::new();
        let mut now = from;
        while now < to {
            let Some(t) = talk.as_mut() else { break };
            let (send, wake) = t.tick(now, ready);
            if send {
                sent.push(now);
            }
            if wake.is_none() {
                *talk = None;
            }
            now += frame;
        }
        sent
    }

    #[test]
    fn spaces_wait_for_the_share_then_repeat() {
        let mut talk = Some(Talk::new(0.0));
        assert!(run(&mut talk, 0.0, 1.0, 0.016, false).is_empty());
        let sent = run(&mut talk, 1.0, 2.0, 0.016, true);
        assert_eq!(sent[0], 1.0, "the first space goes as soon as it's ready");
        for w in sent.windows(2) {
            assert!(w[1] - w[0] >= SPACE_REPEAT - 1e-9, "{w:?}");
            assert!(w[1] - w[0] < SPACE_REPEAT + 0.017, "{w:?}");
        }
    }

    #[test]
    fn slow_frames_send_one_space_each_not_a_burst() {
        let mut talk = Some(Talk::new(0.0));
        let sent = run(&mut talk, 0.0, 1.0, 0.25, true);
        assert_eq!(sent, [0.0, 0.25, 0.5, 0.75]);
    }

    #[test]
    fn spaces_trail_on_after_stopping_then_end() {
        let mut t = Talk::new(0.0);
        t.release(1.0);
        // Stopping twice doesn't stretch the tail.
        t.release(1.2);
        let mut talk = Some(t);
        let sent = run(&mut talk, 1.0, 3.0, 0.01, true);
        assert!(sent.last().is_some_and(|&at| at < 1.0 + TALK_TAIL && at > 1.0 + TALK_TAIL - 2.0 * SPACE_REPEAT), "{sent:?}");
        assert!(talk.is_none(), "talking ends with the tail");
        // The last wake is the tail's end, not past it.
        let mut t = Talk::new(0.0);
        t.release(0.0);
        assert_eq!(t.tick(TALK_TAIL - 0.01, false).1, Some(TALK_TAIL - 0.01 + SPACE_REPEAT).map(|w: f64| w.min(TALK_TAIL)));
    }
}
