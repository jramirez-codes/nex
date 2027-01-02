//! The floating keyboard button (mobile: Android and iOS): a tap toggles the keyboard, a drag
//! is a joystick for the arrow keys (each sent once the finger settles on it, or as a quick
//! flick lifts), spinning it round is Esc with no arrows, a double-tap arms Ctrl for the next
//! key; none of it reaches the terminal underneath, or an Agents card under it.

use egui::{Event, Key, Modifiers, Pos2, Vec2};

use crate::app::App;
use crate::app::chrome::keyboard_button::SETTLE;
use crate::app::input::keymap;
use crate::app::input::press::DOUBLE_TAP;
#[cfg(unix)]
use crate::app::tests::TempDir;
use crate::app::tests::{PHONE, STEP, TestApp, btn};
use crate::pane::PaneKind;
use crate::platform::ShortcutStyle;
use crate::ui::overlays::painted;

/// Frames with nothing happening for `secs`; whether the last asked for the keyboard.
pub(super) fn wait(s: &mut TestApp, secs: f64) -> bool {
    let mut ime = false;
    for _ in 0..(secs / STEP).ceil() as usize {
        ime = s.frame_wants_keyboard(vec![]);
    }
    ime
}

/// A tap, then long enough for it to count as one (not half of a double-tap).
fn tap_and_settle(s: &mut TestApp, pos: Pos2) -> bool {
    s.click(pos);
    wait(s, DOUBLE_TAP + 0.05)
}

/// An app as on a phone: an on-screen keyboard, and Android's shortcuts (Ctrl+E, not the
/// Cmd+E nex uses on macOS), whatever OS the tests run on.
///
/// Its terminal runs a stand-in that ignores Ctrl-C, not the login shell: a `^C` the tests
/// type would end a shell still starting up (on a busy machine), closing the pane under
/// them. It's waited for until it ignores it.
pub(super) fn phone() -> TestApp {
    // Only Unix sets the stand-in in it.
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut cfg = crate::config::Config::default();
    #[cfg(unix)]
    let (dir, ready) = {
        let dir = TempDir::new("test-phone");
        let (script, ready) = (dir.join("shell"), dir.join("ready"));
        std::fs::write(&script, format!("#!/bin/sh\ntrap '' INT\n: > '{}'\nexec sleep 600\n", ready.display())).unwrap();
        std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        cfg.command = Some(script.display().to_string());
        (dir, ready)
    };
    let mut s = TestApp::new(cfg, PHONE);
    s.app.chrome.soft_keyboard = true;
    s.app.bindings = keymap::bindings_for(ShortcutStyle::Ctrl);
    // The first frame opens the terminal. These run before the tests' clock starts at 0, so
    // time only goes forward.
    s.t = -100.0;
    s.frame_wants_keyboard(vec![]);
    #[cfg(unix)]
    {
        let start = std::time::Instant::now();
        while !ready.exists() {
            assert!(start.elapsed() < std::time::Duration::from_secs(10), "the stand-in shell didn't start");
            std::thread::sleep(std::time::Duration::from_millis(5));
            s.frame_wants_keyboard(vec![]);
        }
        // It's `sleep` now: the script and its folder aren't needed.
        drop(dir);
    }
    s.t = 0.0;
    s
}

/// What the focused terminal has been sent (and forget it).
pub(super) fn sent(app: &mut App) -> Vec<u8> {
    let id = app.focused_pane().unwrap();
    std::mem::take(&mut *app.panes.terminal(id).unwrap().written.lock().unwrap())
}

fn count(haystack: &[u8], needle: &[u8]) -> usize {
    haystack.windows(needle.len()).filter(|w| *w == needle).count()
}

#[test]
fn a_tap_toggles_the_keyboard() {
    let mut s = phone();
    s.frame_wants_keyboard(vec![]);
    assert!(s.frame_wants_keyboard(vec![]), "a focused terminal asks for the keyboard");
    let rect = s.app.chrome.keyboard_button.rect.expect("the button is there with the keyboard up");
    assert!(s.app.frame.content_area.contains_rect(rect));

    // A tap waits a moment (it could be the first of a double-tap), then puts it away.
    s.click(rect.center());
    assert!(s.frame_wants_keyboard(vec![]), "not yet");
    assert!(!wait(&mut s, DOUBLE_TAP), "put away");
    assert!(s.app.chrome.keyboard_button.hidden);
    assert!(s.app.chrome.keyboard_button.rect.is_some(), "the button stays to bring it back");

    // A tap on the terminal itself doesn't bring it back.
    let term = s.app.frame.term_rects[0].1;
    assert!(!tap_and_settle(&mut s, term.center()));

    let rect = s.app.chrome.keyboard_button.rect.unwrap();
    assert!(tap_and_settle(&mut s, rect.center()), "the button brings it back up");
    assert!(sent(&mut s.app).is_empty(), "no taps reached the shell");
}

#[test]
fn dragging_the_button_sends_arrows_that_repeat_while_held() {
    let mut s = phone();
    wait(&mut s, 0.1);
    sent(&mut s.app);
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();

    s.frame_wants_keyboard(vec![Event::PointerMoved(c), btn(c, true)]);
    s.frame_wants_keyboard(vec![Event::PointerMoved(c + Vec2::new(5.0, 0.0))]);
    assert!(sent(&mut s.app).is_empty(), "inside the dead zone: nothing yet");
    s.frame_wants_keyboard(vec![Event::PointerMoved(c + Vec2::new(30.0, 4.0))]);
    assert!(sent(&mut s.app).is_empty(), "held back until the finger settles");
    wait(&mut s, SETTLE);
    assert_eq!(sent(&mut s.app), b"\x1b[C", "right, once settled");

    // Held there: it repeats.
    wait(&mut s, 1.0);
    let held = sent(&mut s.app);
    assert!(count(&held, b"\x1b[C") >= 4, "repeats while held: {held:?}");

    // Swung round to up: up, once it settles there (and right stops).
    s.frame_wants_keyboard(vec![Event::PointerMoved(c + Vec2::new(0.0, -40.0))]);
    assert!(sent(&mut s.app).is_empty());
    wait(&mut s, SETTLE);
    assert_eq!(sent(&mut s.app), b"\x1b[A");

    // Let go: no more arrows, and it wasn't a tap (the keyboard stays up).
    let up = c + Vec2::new(0.0, -40.0);
    s.frame_wants_keyboard(vec![btn(up, false), Event::PointerGone]);
    assert!(wait(&mut s, 0.5), "still up");
    assert!(sent(&mut s.app).is_empty());
    assert!(!s.app.chrome.keyboard_button.hidden);
}

#[test]
fn spinning_the_joystick_round_sends_esc_once_a_turn() {
    let mut s = phone();
    wait(&mut s, 0.1);
    sent(&mut s.app);
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();
    let at = |turn: f32| c + Vec2::angled(std::f32::consts::TAU * turn) * 30.0;

    s.frame_wants_keyboard(vec![Event::PointerMoved(c), btn(c, true)]);
    // Round once, from pointing right through down (clockwise on screen).
    for i in 0..=36 {
        s.frame_wants_keyboard(vec![Event::PointerMoved(at(i as f32 / 36.0))]);
    }
    let once = sent(&mut s.app);
    assert_eq!(once, b"\x1b", "one Esc and no arrows at all: {once:?}");

    // Held there after the spin: no arrows repeat.
    wait(&mut s, 1.0);
    assert!(sent(&mut s.app).is_empty());

    // Round again the other way.
    for i in (0..36).rev() {
        s.frame_wants_keyboard(vec![Event::PointerMoved(at(i as f32 / 36.0))]);
    }
    assert_eq!(sent(&mut s.app), b"\x1b", "one Esc, no arrows");

    let end = at(0.0);
    s.frame_wants_keyboard(vec![btn(end, false), Event::PointerGone]);
    assert!(wait(&mut s, 0.5), "not a tap: the keyboard stays up");
    assert!(sent(&mut s.app).is_empty());
}

#[test]
fn a_quick_flick_sends_one_arrow() {
    let mut s = phone();
    wait(&mut s, 0.1);
    sent(&mut s.app);
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();

    // Out to the left and up again before it settles: one arrow, as it lifts.
    let left = c + Vec2::new(-30.0, 2.0);
    s.frame_wants_keyboard(vec![Event::PointerMoved(c), btn(c, true)]);
    s.frame_wants_keyboard(vec![Event::PointerMoved(left)]);
    assert!(sent(&mut s.app).is_empty());
    s.frame_wants_keyboard(vec![btn(left, false), Event::PointerGone]);
    assert_eq!(sent(&mut s.app), b"\x1b[D");
    assert!(wait(&mut s, 0.5), "not a tap: the keyboard stays up");
    assert!(sent(&mut s.app).is_empty(), "and no more");

    // Held until it settled: its arrow went then, and lifting adds none.
    s.frame_wants_keyboard(vec![Event::PointerMoved(c), btn(c, true)]);
    s.frame_wants_keyboard(vec![Event::PointerMoved(left)]);
    wait(&mut s, SETTLE);
    s.frame_wants_keyboard(vec![btn(left, false), Event::PointerGone]);
    assert_eq!(sent(&mut s.app), b"\x1b[D");
}

#[test]
fn a_double_tap_arms_ctrl_for_the_next_key() {
    let mut s = phone();
    wait(&mut s, 0.1);
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();

    s.click(c);
    s.click(c);
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    assert!(wait(&mut s, DOUBLE_TAP + 0.05), "the keyboard stays up");
    sent(&mut s.app);

    // A keyboard that sends key events: the key and its text make one ^C.
    let key = Event::Key { key: Key::C, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    s.frame_wants_keyboard(vec![key, Event::Text("c".into())]);
    assert_eq!(sent(&mut s.app), [0x03]);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed, "used up");

    // A keyboard that only sends text: the first character takes Ctrl, the rest are typed.
    s.click(c);
    s.click(c);
    s.frame_wants_keyboard(vec![Event::Text("ax".into())]);
    assert_eq!(sent(&mut s.app), b"\x01x");

    // A second double-tap disarms it.
    s.click(c);
    s.click(c);
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    wait(&mut s, DOUBLE_TAP + 0.05);
    s.click(c);
    s.click(c);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed);
}

#[test]
fn armed_ctrl_runs_ctrl_shortcuts_like_a_held_ctrl() {
    let mut s = phone();
    wait(&mut s, 0.1);
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();
    let shell = s.app.focused_pane().unwrap();
    sent(&mut s.app);

    // A keyboard that sends key events: armed Ctrl, then E, is Ctrl+E: the file explorer.
    s.click(c);
    s.click(c);
    let key = Event::Key { key: Key::E, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    s.frame_wants_keyboard(vec![key, Event::Text("e".into())]);
    wait(&mut s, 0.1);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed, "used up");
    assert_eq!(s.app.panes.ids(PaneKind::Explorer).count(), 1, "Ctrl+E opened the file explorer");
    assert!(s.app.panes.terminal(shell).unwrap().written.lock().unwrap().is_empty(), "no ^E or e reached the shell");

    // A keyboard that only sends text: armed Ctrl, then "g", is Ctrl+G: the Changes pane.
    let mut s = phone();
    wait(&mut s, 0.1);
    let shell = s.app.focused_pane().unwrap();
    sent(&mut s.app);
    s.click(c);
    s.click(c);
    s.frame_wants_keyboard(vec![Event::Text("g".into())]);
    wait(&mut s, 0.1);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed, "used up");
    assert_eq!(s.app.panes.ids(PaneKind::Diff).count(), 1, "Ctrl+G opened the Changes pane");
    assert!(s.app.panes.terminal(shell).unwrap().written.lock().unwrap().is_empty(), "no ^G or g reached the shell");
}

/// A double-tap at `pos`, frame by frame; whether any of its frames asked for the keyboard,
/// and whether all of them did.
fn double_tap(s: &mut TestApp, pos: Pos2) -> (bool, bool) {
    let frames = [
        s.frame_wants_keyboard(vec![Event::PointerMoved(pos), btn(pos, true)]),
        s.frame_wants_keyboard(vec![btn(pos, false), Event::PointerGone]),
        s.frame_wants_keyboard(vec![]),
        s.frame_wants_keyboard(vec![Event::PointerMoved(pos), btn(pos, true)]),
        s.frame_wants_keyboard(vec![btn(pos, false), Event::PointerGone]),
    ];
    (frames.contains(&true), !frames.contains(&false))
}

#[test]
fn a_double_tap_with_the_keyboard_down_leaves_it_down() {
    let mut s = phone();
    s.app.chrome.keyboard_button.hidden = true;
    assert!(!wait(&mut s, 0.1));
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();
    let (any, _) = double_tap(&mut s, c);
    assert!(!any, "no frame of the double-tap brings the keyboard up");
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    assert!(!wait(&mut s, DOUBLE_TAP + 0.05), "nor after it: the first tap didn't act");
    assert!(s.app.chrome.keyboard_button.hidden);

    // Armed with the keyboard down, Ctrl goes with the joystick's arrow.
    sent(&mut s.app);
    s.frame_wants_keyboard(vec![Event::PointerMoved(c), btn(c, true)]);
    s.frame_wants_keyboard(vec![Event::PointerMoved(c + Vec2::new(-40.0, 0.0))]);
    wait(&mut s, SETTLE + 0.05);
    s.frame_wants_keyboard(vec![btn(c, false), Event::PointerGone]);
    assert_eq!(sent(&mut s.app), b"\x1b[1;5D", "Ctrl+Left");
    assert!(!s.app.chrome.keyboard_button.ctrl_armed, "used up");
    assert!(!wait(&mut s, 0.3), "the keyboard is still down");

    // Disarming with a second double-tap doesn't bring it up either.
    double_tap(&mut s, c);
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    wait(&mut s, DOUBLE_TAP + 0.05);
    let (any, _) = double_tap(&mut s, c);
    assert!(!any && !s.app.chrome.keyboard_button.ctrl_armed);
    assert!(!wait(&mut s, DOUBLE_TAP + 0.05));

    // A single tap still brings it up, and Ctrl armed before stays armed for the key.
    double_tap(&mut s, c);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(tap_and_settle(&mut s, c), "a tap brings it up");
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    sent(&mut s.app);
    s.frame_wants_keyboard(vec![Event::Text("c".into())]);
    assert_eq!(sent(&mut s.app), [0x03]);
}

#[test]
fn a_double_tap_with_the_keyboard_up_leaves_it_up() {
    let mut s = phone();
    assert!(wait(&mut s, 0.1));
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();
    let (_, all) = double_tap(&mut s, c);
    assert!(all, "no frame of the double-tap puts the keyboard away");
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    assert!(wait(&mut s, DOUBLE_TAP + 0.05), "nor after it");
    assert!(!s.app.chrome.keyboard_button.hidden);
}

#[test]
fn the_agents_tab_has_the_button_too() {
    let mut s = phone();
    wait(&mut s, 0.1);
    s.app.toggle_agents_tab();
    assert!(!wait(&mut s, 0.1), "the keyboard starts down on the Agents tab");
    let rect = s.app.chrome.keyboard_button.rect.expect("the button is there");
    assert!(tap_and_settle(&mut s, rect.center()), "a tap brings it up");

    // Back on the terminal, the keyboard is as it was there.
    s.app.toggle_agents_tab();
    assert!(wait(&mut s, 0.1));
}

#[test]
fn no_button_without_an_on_screen_keyboard() {
    let mut s = TestApp::new(crate::config::Config::default(), PHONE);
    s.app.chrome.keyboard_button.hidden = true;
    s.frame_wants_keyboard(vec![]);
    s.frame_wants_keyboard(vec![]);
    assert!(s.app.chrome.keyboard_button.rect.is_none());
}

#[test]
fn armed_ctrl_turns_the_close_button_into_a_pin() {
    let mut s = phone();
    wait(&mut s, 0.1);
    let c = s.app.chrome.keyboard_button.rect.unwrap().center();
    let id = s.app.focused_pane().unwrap();
    let card = s.app.frame.card_rects.iter().find(|(p, _)| *p == id).unwrap().1;
    // The header's first button (the ×), right to left.
    let close = Pos2::new(card.right() - 22.0, card.top() + s.app.header_height() / 2.0 + 1.0);

    s.click(c);
    s.click(c);
    assert!(s.app.chrome.keyboard_button.ctrl_armed);
    wait(&mut s, DOUBLE_TAP + 0.05);

    s.click(close);
    wait(&mut s, 0.1);
    assert!(s.app.is_sticky(id), "pinned, not closed");
    assert!(s.app.panes.is_terminal(id));
    assert!(!s.app.chrome.keyboard_button.ctrl_armed, "used up");

    // Without Ctrl, the pinned pane's button is the pin: a tap unpins it.
    s.click(close);
    wait(&mut s, 0.1);
    assert!(!s.app.is_sticky(id));
    assert!(s.app.panes.is_terminal(id));
}

#[test]
fn a_tap_on_the_button_over_an_agents_card_is_the_buttons_not_the_cards() {
    use std::time::{Duration, Instant};

    use crate::agents::model::{AgentKind, Probe, Source};

    let mut s = phone();
    wait(&mut s, 0.1);
    s.app.toggle_agents_tab();
    // Enough agents that the cards run down past the button.
    s.app.timers.last_proc_poll = Instant::now() + Duration::from_secs(3600);
    let now = Instant::now();
    let probes = (0..16)
        .map(|i| Probe {
            pane: crate::agents::model::AgentKey::Pane(1000 + i),
            tab: None,
            kind: AgentKind::CLAUDE,
            title: format!("Agent {i}"),
            mark: None,
            cwd: None,
            session_name: None,
            session_status: Some("busy".into()),
            attention: false,
            last_output: now - Duration::from_secs(30),
            last_input: now - Duration::from_secs(30),
            source: Source::Local,
            reported: None,
            team: Default::default(),
        })
        .collect();
    s.app.agents.tracker.update(probes, now);
    wait(&mut s, 0.5);
    let id = s.app.tabs.home().unwrap().root.iter().find(|p| s.app.panes.agents(*p).is_some()).unwrap();
    let rect = s.app.chrome.keyboard_button.rect.expect("the button is there");
    // The keyboard's highlight shows: a tap on the pane would put it away.
    s.app.panes.agents_mut(id).unwrap().key(egui::Key::Home, egui::Modifiers::NONE);
    let before = s.app.panes.agents(id).unwrap().selected;
    assert!(s.app.panes.agents(id).unwrap().highlighted().is_some());

    // The button's tap brings the keyboard up; the card under it isn't opened.
    assert!(tap_and_settle(&mut s, rect.center()), "a tap brings the keyboard up");
    let agents = s.app.panes.agents(id).unwrap();
    assert_eq!(agents.selected, before, "no card was jumped to");
    assert!(agents.highlighted().is_some(), "no card was jumped to");
    // Nor is it by a drag (the joystick) or a hold.
    let c = rect.center();
    s.frame_wants_keyboard(vec![Event::PointerMoved(c), btn(c, true)]);
    s.frame_wants_keyboard(vec![Event::PointerMoved(c + Vec2::new(-30.0, 0.0))]);
    wait(&mut s, 0.3);
    s.frame_wants_keyboard(vec![btn(c + Vec2::new(-30.0, 0.0), false), Event::PointerGone]);
    wait(&mut s, 0.1);
    assert!(s.app.panes.agents(id).unwrap().highlighted().is_some(), "no card was jumped to");

    // The same card, tapped away from the button, opens.
    tap_and_settle(&mut s, Pos2::new(60.0, c.y));
    assert!(s.app.panes.agents(id).unwrap().highlighted().is_none(), "the card was jumped to");
}

#[test]
fn the_button_says_where_it_is_painted() {
    let mut s = phone();
    s.frames(2);
    let rect = s.app.chrome.keyboard_button.rect.expect("the button");
    s.pass(|_, ctx| assert!(painted::rects(ctx).iter().any(|r| r.contains(rect.center())), "gliding, it is not where its presses are claimed"));
}
