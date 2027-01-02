//! The floating keyboard button (mobile: Android and iOS): a round glass button in the
//! bottom-right corner of a terminal or the Agents tab, above the on-screen keyboard when it's
//! up.
//!
//! - A tap puts the keyboard away or brings it back (it also goes away the usual system
//!   ways, and nex leaves it down until the button brings it back).
//! - A drag makes it a joystick: the button opens into a track, a knob follows the finger,
//!   and the arrow key it points to repeats, faster the further it is pushed. An arrow waits
//!   until the finger has settled on it (pointing one way, hardly turning, for [`SETTLE`](gesture::SETTLE)), so
//!   a quick flick out and back up is a nudge: one arrow, sent as it lifts.
//! - Spinning it round in a full circle (either way) is a silent circle: Esc, once a turn, and
//!   no arrows, since a finger going round never settles. Past [`SPIN_QUIET`](gesture::SPIN_QUIET) of turning no
//!   arrows go at all until it comes back to the center, and a lift after a spin sends nothing.
//! - A double-tap arms Ctrl for the next key (`^C` is double-tap, then `c`) or for a tap on a
//!   link (which opens it, as Ctrl+click does: see `input/mouse/`); a second double tap
//!   disarms it. It leaves the keyboard as it was: neither half is a tap, and arming Ctrl
//!   doesn't bring the keyboard up (the next key can be an arrow from the joystick, a link or
//!   a pane's button, or a tap on this button first to bring the keyboard up).
//! - Holding it still (in a terminal) talks to Claude Code's voice mode, which records while
//!   Space is held: a terminal sees that as fast repeated spaces, and the on-screen keyboard
//!   can't send them (holding its Space moves its cursor). After [`HOLD_TO_TALK`] the button
//!   turns red, the microphone is shared with the pane's host (`app/ssh/mic.rs`), and once the
//!   host can record, a space goes to the terminal every [`SPACE_REPEAT`](gesture::SPACE_REPEAT). Letting go
//!   leaves it listening, and a tap stops it (a long press or a drag does too). The spaces go on
//!   for [`TALK_TAIL`](gesture::TALK_TAIL) after that, so the last words get through the share's delay. A tap
//!   during the tail does nothing, and a hold starts again. It also stops when another pane is
//!   focused or nex is left, and the screen stays on meanwhile.
//!
//! While the focused note is being read the button plays and pauses it (play and pause are its
//! glyphs), and the keyboard stays down; once the reading closes the keyboard is as it was. Every
//! tap acts at once, a drag sends the arrows (sentence and speed), and there is no Ctrl, no talk
//! and no Esc from a full circle, which would close the reading by accident. A press doesn't
//! carry across a reading opening or closing.
//!
//! Telling a tap from a double-tap means a tap acts a moment after it lifts. The timing rules
//! are plain functions ([`lift`](gesture::lift),
//! [`hold_turns_to_talk`](gesture::hold_turns_to_talk), [`Talk::tick`](gesture::Talk::tick)),
//! and so are telling a spin ([`Spin::turn`](gesture::Spin::turn)), a settled finger
//! ([`Settle`](gesture::Settle)) and a nudge ([`nudge`](gesture::nudge)), tested in
//! `gesture.rs`.
//!
//! The gesture model is in `gesture.rs` and the painting in `paint.rs`; this file is the
//! button's state and its `App` glue.

mod gesture;
mod paint;

use egui::{Id, Key, Modifiers, Order, Pos2, Rect, Vec2};

use crate::app::App;
use crate::app::chrome::keyboard_button::gesture::{
    DEAD_ZONE, Lift, SPRING_TIME, Settle, Spin, Talk, direction, hold_turns_to_talk, knob_travel, lift, nudge, repeat_interval, tap_due,
};
use crate::app::input::press::{DOUBLE_TAP, FIRST_REPEAT, HOLD_TO_TALK};
use crate::pane::{PaneId, SoftKeys};
use crate::platform::{self, Haptic};
use crate::project_notes::editor::reading::ReadingState;
use crate::ui::motion::glide::{animations, damped_spring};

pub(in crate::app) use crate::app::chrome::keyboard_button::gesture::SETTLE;
#[cfg(test)]
pub(in crate::app) use crate::app::chrome::keyboard_button::gesture::TALK_TAIL;

/// Apple's minimum tap target.
pub(in crate::app) const SIZE: f32 = 44.0;
/// From the right and bottom edges of the content area.
const MARGIN: f32 = 12.0;
/// How long the button takes to fade in.
const FADE_TIME: f32 = 0.15;

/// Where the button goes in `area` (the content area).
pub(in crate::app) fn button_rect(area: Rect) -> Rect {
    let min = Pos2::new(area.right() - MARGIN - SIZE, area.bottom() - MARGIN - SIZE);
    Rect::from_min_size(min, Vec2::splat(SIZE))
}

/// Make the button a widget on top of everything, so egui hands presses on it to the button
/// and not to a widget drawn underneath (an Agents card or row, a pane's header button).
/// The button reads its own presses from the raw events; this only shadows what's below.
/// egui hit-tests against the last frame's widgets, so it holds from the next frame on.
fn claim_presses(ctx: &egui::Context, rect: Rect) {
    egui::Area::new(Id::new("keyboard-button-hit")).order(Order::Foreground).fixed_pos(rect.min).show(ctx, |ui| {
        ui.allocate_rect(rect, egui::Sense::click_and_drag());
    });
}

/// What the button's keys go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Target {
    Terminal,
    Agents,
    /// A note being read: a tap plays and pauses, a drag sends the arrows.
    Reading,
}

/// The keyboard button's state, kept across frames.
#[derive(Default)]
pub(in crate::app) struct KeyboardButton {
    /// The keyboard is down over terminals, and nex keeps it down until the button is tapped.
    pub hidden: bool,
    /// The keyboard is up over an Agents pane (it starts down there: the pane is mostly
    /// looked at, and the joystick moves through it).
    pub agents_keyboard: bool,
    /// Where the button was this frame, for taps (`None` while it isn't shown).
    pub rect: Option<Rect>,
    /// Ctrl is armed (double-tap): the next key goes to the program with Ctrl held.
    pub ctrl_armed: bool,
    /// A finger on the button.
    press: Option<Press>,
    /// When the last tap lifted, while it's still waiting to see if it's a double-tap.
    pending_tap: Option<f64>,
    /// What the system last said about the keyboard, to notice it coming up or going away.
    last_visible: Option<bool>,
    /// The pane focused last frame: Ctrl armed for one pane isn't kept for another.
    last_focus: Option<PaneId>,
    /// The knob let go: where it was and when, as it springs back to the center.
    spring: Option<(Vec2, f64)>,
    /// When Ctrl was last armed, for the button's pulse.
    armed_at: f64,
    /// When the joystick last sent an arrow, for its chevron's tick.
    tick_at: f64,
    /// Hold-to-talk is sending spaces (through the tail after it's stopped, too).
    talk: Option<Talk>,
    /// The screen was asked to stay on, for talking.
    screen_kept: bool,
    /// The button was for a reading last frame: a press doesn't carry across the change.
    reading: bool,
}

/// A finger on the button.
struct Press {
    origin: Pos2,
    /// From where it went down to where it is.
    offset: Vec2,
    /// It moved past the dead zone: the press is the joystick.
    stick: Option<Stick>,
    /// When it went down.
    down_at: f64,
    /// It was held still long enough to talk (even if the share was refused), or went down
    /// while listening: lifting it isn't a tap.
    talking: bool,
    /// It went down while listening, or in the tail after: lifting it stops (or does nothing
    /// more), and isn't a tap.
    stops: bool,
}

struct Stick {
    /// The arrow being pointed to, `None` while the finger is back inside the dead zone.
    dir: Option<Key>,
    /// When the arrow repeats next (once it has settled).
    next: f64,
    /// How far the finger has gone round the center.
    spin: Spin,
    /// Whether the finger has settled on `dir` yet (`None` inside the dead zone).
    settle: Option<Settle>,
    /// The drag has sent a key (an arrow or Esc): lifting it isn't a nudge.
    sent: bool,
}

impl KeyboardButton {
    /// Whether the keyboard is (to be) down for `target`.
    pub(in crate::app) fn down(&self, target: Target) -> bool {
        match target {
            Target::Terminal => self.hidden,
            Target::Agents => !self.agents_keyboard,
            Target::Reading => true,
        }
    }

    fn set_down(&mut self, target: Target, down: bool) {
        match target {
            Target::Terminal => self.hidden = down,
            Target::Agents => self.agents_keyboard = !down,
            // The keyboard is as it was once the reading closes.
            Target::Reading => {}
        }
    }

    /// Whether talking is on, and not yet stopped.
    pub(in crate::app) fn listening(&self) -> bool {
        self.talk.is_some_and(|t| t.until.is_none())
    }

    /// Whether a finger is on the button, as far as it knows.
    #[cfg(test)]
    pub(in crate::app) fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// Whether the screen was asked to stay on, and not yet let go.
    #[cfg(test)]
    pub(in crate::app) fn keeps_screen_on(&self) -> bool {
        self.screen_kept
    }

    /// Whether the button is being used as a joystick.
    fn stick_active(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.stick.is_some())
    }

    /// The knob's offset from the center at time `now`.
    fn knob(&self, now: f64) -> Vec2 {
        match (&self.press, self.spring) {
            (Some(p), _) if p.stick.is_some() => knob_travel(p.offset),
            (_, Some((from, at))) if now - at < SPRING_TIME => from * damped_spring(now - at),
            _ => Vec2::ZERO,
        }
    }
}

impl App {
    /// The reading in the focused pane, if it is a note being read.
    pub(in crate::app) fn focused_reading(&self) -> Option<ReadingState> {
        self.panes.note(self.focused_pane()?)?.reading()
    }

    /// What the keyboard and the button are for this frame: a focused terminal, Agents pane
    /// or note being read, with nothing in the way (a drag, a dialog, a pinch).
    pub(in crate::app) fn keyboard_target(&self, ctx: &egui::Context) -> Option<Target> {
        if self.input.pane_drag.is_some() || self.input.mouse.pinching() {
            return None;
        }
        self.target_behind_gestures(ctx)
    }

    /// [`keyboard_target`](Self::keyboard_target), also while a pane drag or a pinch hides the
    /// button: talking goes on through those.
    fn target_behind_gestures(&self, ctx: &egui::Context) -> Option<Target> {
        if !self.chrome.soft_keyboard || ctx.memory(|m| m.top_modal_layer()).is_some() {
            return None;
        }
        let keys = self.pane_kind(self.focused_pane()?)?.soft_keys()?;
        if self.focused_reading().is_some() {
            return Some(Target::Reading);
        }
        match keys {
            SoftKeys::Shell => Some(Target::Terminal),
            SoftKeys::Commands => Some(Target::Agents),
        }
    }

    /// Follow the keyboard when the system moves it: put away with the back gesture, nex
    /// keeps it down; brought back by Android (returning to the app), nex keeps it up.
    fn follow_system_keyboard(&mut self, target: Option<Target>) {
        let kb = &mut self.chrome.keyboard_button;
        let visible = platform::soft_keyboard_visible();
        if visible != kb.last_visible {
            kb.last_visible = visible;
            if let (Some(target), Some(visible)) = (target, visible) {
                kb.set_down(target, !visible);
            }
        }
    }

    /// Draw the button and read its taps, double-taps and drags. Runs before `handle_mouse`,
    /// which leaves presses on the button alone.
    pub(in crate::app) fn keyboard_button(&mut self, ctx: &egui::Context) {
        let target = self.keyboard_target(ctx);
        self.follow_system_keyboard(target);
        let reading = self.forget_stale_button_state(ctx, target);
        // It waits for the connect handoff to finish, then fades in as usual.
        let shown = target.is_some() && self.anim.handoff.is_none();
        let fade = if animations(ctx) {
            ctx.animate_bool_with_time(Id::new("keyboard-button"), shown, FADE_TIME)
        } else if shown {
            1.0
        } else {
            0.0
        };
        let now = ctx.input(|i| i.time);
        let Some(target) = target else {
            let kb = &mut self.chrome.keyboard_button;
            kb.rect = None;
            kb.press = None;
            kb.pending_tap = None;
            if self.target_behind_gestures(ctx) == Some(Target::Terminal) {
                self.hold_to_talk(ctx, now);
                self.keep_screen_on_while_talking();
            } else {
                self.end_talking();
            }
            return;
        };
        let rect = button_rect(self.frame.content_area);
        self.chrome.keyboard_button.rect = Some(rect);
        claim_presses(ctx, rect);
        if reading {
            let kb = &mut self.chrome.keyboard_button;
            kb.ctrl_armed = false;
            kb.talk = None;
            kb.pending_tap = None;
        }

        self.button_pointer_events(ctx, rect, now, target);
        if self.chrome.keyboard_button.press.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            self.cancel_button_press(now);
        }
        if target == Target::Terminal {
            self.hold_to_talk(ctx, now);
        }
        self.repeat_arrow(ctx, now, target);
        self.settle_pending_tap(ctx, now, target);
        self.paint_keyboard_button(ctx, rect, fade, target, now);
        self.keep_screen_on_while_talking();
    }

    /// Stop talking at once and let the screen sleep again: there is no terminal to talk to.
    /// For frames that don't get as far as [`keyboard_button`](Self::keyboard_button), too.
    pub(in crate::app) fn end_talking(&mut self) {
        self.chrome.keyboard_button.talk = None;
        self.keep_screen_on_while_talking();
    }

    /// No finger holds the screen awake while talking, so nex asks for it.
    fn keep_screen_on_while_talking(&mut self) {
        let kb = &mut self.chrome.keyboard_button;
        let talking = kb.talk.is_some();
        if talking != kb.screen_kept {
            kb.screen_kept = talking;
            platform::keep_screen_on(talking);
        }
    }

    /// Drops what the button was in the middle of when what it acts on changed: Ctrl armed or
    /// talking when the focus moved to another pane, and a press or a tap from before a
    /// reading opened or closed. Talking also ends when nex is left, so that it doesn't start
    /// listening again by itself on return. Returns whether the button is over a reading.
    fn forget_stale_button_state(&mut self, ctx: &egui::Context, target: Option<Target>) -> bool {
        // The app is suspended in between, so the frame after coming back may say focused again:
        // the event counts too.
        let left = ctx.input(|i| !i.focused || i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
        // iOS suspends nex without always saying the focus went. A press from before is over too:
        // it mustn't turn to talking on return.
        let suspended = platform::take_suspended();
        if suspended {
            self.chrome.keyboard_button.press = None;
        }
        if left || suspended {
            self.chrome.keyboard_button.talk = None;
        }
        let focus = self.focused_pane();
        if focus != self.chrome.keyboard_button.last_focus {
            self.chrome.keyboard_button.last_focus = focus;
            self.chrome.keyboard_button.ctrl_armed = false;
            self.chrome.keyboard_button.talk = None;
        }
        // A press from before a reading opened or closed isn't the other one's tap.
        let reading = target == Some(Target::Reading);
        let kb = &mut self.chrome.keyboard_button;
        if std::mem::replace(&mut kb.reading, reading) != reading {
            kb.press = None;
            kb.pending_tap = None;
        }
        reading
    }

    /// This frame's pointer events, in order: a press on the button (in `rect`) starts one,
    /// moves steer the joystick, a release ends the press, and a touch the system took
    /// cancels it.
    fn button_pointer_events(&mut self, ctx: &egui::Context, rect: Rect, now: f64, target: Target) {
        let events = ctx.input(crate::app::input::pointer_events);
        for event in events {
            match event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. } => {
                    if rect.contains(pos) {
                        let kb = &mut self.chrome.keyboard_button;
                        let (talking, stops) = (kb.listening(), kb.talk.is_some());
                        kb.press = Some(Press { origin: pos, offset: Vec2::ZERO, stick: None, down_at: now, talking, stops });
                        kb.spring = None;
                    }
                }
                egui::Event::PointerMoved(pos) => self.joystick_move(pos, now),
                egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: false, .. } => self.release(ctx, now, target),
                // A touch that ends without a release (the system took it): no tap.
                egui::Event::PointerGone => self.cancel_button_press(now),
                _ => {}
            }
        }
    }

    /// A tap with no second one after it: it was a tap, and shows or hides the keyboard.
    /// Until that is known, asks for a frame when it will be.
    fn settle_pending_tap(&mut self, ctx: &egui::Context, now: f64, target: Target) {
        if let Some(at) = self.chrome.keyboard_button.pending_tap {
            if tap_due(Some(at), now) {
                self.chrome.keyboard_button.pending_tap = None;
                let down = self.chrome.keyboard_button.down(target);
                self.chrome.keyboard_button.set_down(target, !down);
            } else {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(DOUBLE_TAP - (now - at)));
            }
        }
    }

    /// A press held still turns to talking; while talking, spaces go to the terminal.
    fn hold_to_talk(&mut self, ctx: &egui::Context, now: f64) {
        if let Some(press) = self.chrome.keyboard_button.press.as_mut()
            && !press.talking
        {
            if hold_turns_to_talk(press.down_at, press.stick.is_none(), now) {
                press.talking = true;
                press.stops = false;
                self.chrome.keyboard_button.pending_tap = None;
                if self.share_mic_for_talk(ctx) {
                    self.chrome.keyboard_button.talk = Some(Talk::new(now));
                    platform::haptic(Haptic::Confirm);
                }
            } else if press.stick.is_none() {
                // Wake when it would turn.
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(HOLD_TO_TALK - (now - press.down_at)));
            }
        }
        let Some(mut talk) = self.chrome.keyboard_button.talk else { return };
        // No share any more (it failed, or was stopped): nothing to talk through.
        let Some(ready) = self.mic_ready_for_talk() else {
            self.chrome.keyboard_button.talk = None;
            return;
        };
        let (send, wake) = talk.tick(now, ready);
        if send && let Some(t) = self.focused_terminal() {
            t.input(b" ".to_vec());
        }
        self.chrome.keyboard_button.talk = wake.map(|_| talk);
        if let Some(at) = wake {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64((at - now).max(0.0)));
        }
    }

    /// The finger moved: past the dead zone the press is the joystick, pointing to an arrow
    /// (sent once it settles, in `repeat_arrow`) and sending Esc for each full circle. Not
    /// while talking.
    fn joystick_move(&mut self, pos: Pos2, now: f64) {
        let Some(press) = self.chrome.keyboard_button.press.as_mut() else { return };
        if press.talking {
            return;
        }
        press.offset = pos - press.origin;
        let distance = press.offset.length();
        let out = distance > DEAD_ZONE;
        let dir = out.then(|| direction(press.offset));
        let circle = match &mut press.stick {
            None if out => {
                let mut spin = Spin::default();
                spin.turn(press.offset);
                let settle = Some(Settle::new(press.offset, now));
                press.stick = Some(Stick { dir, next: now, spin, settle, sent: false });
                false
            }
            Some(stick) => {
                stick.dir = dir;
                match (&mut stick.settle, out) {
                    (Some(settle), true) => settle.moved(press.offset, now),
                    (settle, true) => *settle = Some(Settle::new(press.offset, now)),
                    (settle, false) => *settle = None,
                }
                let circle = stick.spin.turn(press.offset);
                stick.sent |= circle;
                circle
            }
            None => false,
        };
        // A circle doesn't close a reading: too easy to do by accident.
        if circle && self.focused_reading().is_none() {
            self.key_to_pane(Key::Escape, Modifiers::NONE);
            self.chrome.keyboard_button.tick_at = now;
            platform::haptic(Haptic::Confirm);
        }
    }

    /// Send the joystick's arrow once the finger has settled on it, then repeat it while it's
    /// held there. Never while spinning.
    fn repeat_arrow(&mut self, ctx: &egui::Context, now: f64, target: Target) {
        let Some(press) = self.chrome.keyboard_button.press.as_mut() else { return };
        let distance = press.offset.length();
        let Some(stick) = press.stick.as_mut() else { return };
        if stick.spin.spinning {
            return;
        }
        let Some(settle) = stick.settle.as_mut() else { return };
        let dir = settle.dir;
        let send = if settle.due(now) {
            stick.next = now + FIRST_REPEAT;
            true
        } else if settle.held && now >= stick.next {
            stick.next = now + repeat_interval(distance);
            true
        } else {
            false
        };
        let wake = if settle.held { stick.next } else { settle.since + SETTLE };
        if send {
            stick.sent = true;
            self.send_arrow(dir, now, target);
            if target == Target::Reading {
                // The button runs after the panes are drawn.
                ctx.request_repaint();
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((wake - now).max(0.0)));
    }

    /// One arrow from the joystick, with Ctrl if it's armed (in a terminal).
    fn send_arrow(&mut self, dir: Key, now: f64, target: Target) {
        let mut mods = Modifiers::NONE;
        if target == Target::Terminal && std::mem::take(&mut self.chrome.keyboard_button.ctrl_armed) {
            mods = Modifiers::CTRL;
        }
        self.key_to_pane(dir, mods);
        self.chrome.keyboard_button.tick_at = now;
        platform::haptic(Haptic::Tick);
    }

    /// The finger lifted: a tap (or the second of a double-tap), the end of a drag or of the
    /// hold that started talking, or a press that stops it.
    fn release(&mut self, ctx: &egui::Context, now: f64, target: Target) {
        let kb = &mut self.chrome.keyboard_button;
        let Some(press) = kb.press.take() else { return };
        let mut arrow = None;
        let mut play = false;
        match lift(press.stick.is_some(), press.talking, press.stops, kb.pending_tap, now) {
            Lift::Stick => {
                kb.spring = Some((knob_travel(press.offset), now));
                arrow = press.stick.as_ref().and_then(|s| nudge(s.sent, s.spin.most, s.dir));
            }
            // It goes on listening.
            Lift::Talk => {}
            Lift::StopTalk => {
                let listening = kb.listening();
                if let Some(talk) = kb.talk.as_mut() {
                    talk.release(now);
                }
                if listening {
                    platform::haptic(Haptic::Release);
                }
            }
            // Reading: every tap plays or pauses at once, so a double-tap does both.
            Lift::Tap | Lift::DoubleTap if target == Target::Reading => play = true,
            Lift::DoubleTap => {
                kb.pending_tap = None;
                kb.ctrl_armed = !kb.ctrl_armed;
                // The keyboard stays as it was: only a tap moves it.
                if kb.ctrl_armed {
                    kb.armed_at = now;
                    platform::haptic(Haptic::Confirm);
                } else {
                    platform::haptic(Haptic::Release);
                }
            }
            Lift::Tap => {
                kb.pending_tap = Some(now);
                platform::haptic(Haptic::Tap);
            }
        }
        if play {
            self.key_to_pane(Key::Space, Modifiers::NONE);
            platform::haptic(Haptic::Tap);
        }
        // A quick flick that never settled: one arrow, as it lifts.
        if let Some(dir) = arrow {
            self.send_arrow(dir, now, target);
        }
        if target == Target::Reading {
            ctx.request_repaint();
        }
    }

    /// The touch ended without a release (the system took it): no tap. It stops no talking:
    /// phones send this after every lift too, in the same frame as the release.
    fn cancel_button_press(&mut self, now: f64) {
        let kb = &mut self.chrome.keyboard_button;
        if let Some(press) = kb.press.take()
            && press.stick.is_some()
        {
            kb.spring = Some((knob_travel(press.offset), now));
        }
    }
}
