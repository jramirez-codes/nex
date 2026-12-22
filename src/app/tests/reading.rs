//! The Reading aid in the whole app: from the edit menu, its keys, and the phone's round button.

use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, Pos2, TouchPhase, Vec2};

use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::app::Action;
use crate::app::input::keymap;
use crate::app::input::press::DOUBLE_TAP;
use crate::app::tests::{STEP, TempDir, TestApp, btn};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::{Axis, PaneId};
use crate::platform::ShortcutStyle;
use crate::project_notes::Folder;
use crate::session::PaneKind;
use crate::ui::edit_menu::{MenuItem, MenuStyle};

/// The window: a phone's.
const PHONE: Vec2 = Vec2::new(400.0, 800.0);

/// A desktop's window.
const DESKTOP: Vec2 = Vec2::new(1400.0, 800.0);

/// About four sentences on lines of their own.
const NOTE: &str = "One short sentence here.\nThen another one follows it.\nA third sentence is on this line.\nAnd the last one ends it.\n";

/// One frame with `events`; whether it asked for the on-screen keyboard (IME output).
fn frame(s: &mut TestApp, events: Vec<Event>) -> bool {
    s.frame(events).platform_output.ime.is_some()
}

/// Frames with nothing happening for `secs`; whether any asked for the keyboard.
fn wait(s: &mut TestApp, secs: f64) -> bool {
    let mut ime = false;
    for _ in 0..(secs / STEP).ceil() as usize {
        ime |= frame(s, vec![]);
    }
    ime
}

/// A tap on `pos`; whether either frame asked for the keyboard.
fn tap(s: &mut TestApp, pos: Pos2) -> bool {
    let down = frame(s, vec![Event::PointerMoved(pos), btn(pos, true)]);
    frame(s, vec![btn(pos, false), Event::PointerGone]) || down
}

/// A window of size `screen` with a focused note pane holding [`NOTE`], and its folder.
fn note_window(screen: Vec2, soft_keyboard: bool) -> (TestApp, TempDir, PaneId) {
    let mut s = TestApp::new(Config { command: Some("sleep 3600".into()), ..Config::default() }, screen);
    s.app.chrome.soft_keyboard = soft_keyboard;
    s.app.bindings = keymap::bindings_for(ShortcutStyle::Ctrl);
    s.frames(1);
    let shell = s.app.focused_pane().unwrap();
    s.app.split_agents(&s.ctx, shell, Axis::Horizontal);
    let agents = s.app.panes.ids(PaneKind::Agents).next().unwrap();
    let dir = TempDir::new("reading-notes");
    let file = notes::create(dir.path(), "Plan", NOTE, &Author::You, now_ms()).map(|n| n.file).expect("a note");
    let request = crate::agents::Request::OpenNote { folder: Folder::local(dir.path().to_path_buf()), file };
    s.app.pane_requests.push((agents, PaneRequest::Agents(request)));
    s.frames(2);
    let id = s.app.panes.ids(PaneKind::Note).next().expect("a note pane");
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.app.panes.note(id).unwrap().text().is_empty() && Instant::now() < deadline {
        s.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    s.frames(30);
    assert_eq!(s.app.focused_pane(), Some(id));
    (s, dir, id)
}

/// A phone with the note focused, and where the round button is.
fn phone() -> (TestApp, TempDir, PaneId, Pos2) {
    let (s, dir, id) = note_window(PHONE, true);
    let c = s.app.chrome.keyboard_button.rect.expect("the button").center();
    (s, dir, id, c)
}

/// Read the whole note.
fn start(s: &mut TestApp, id: PaneId) {
    let n = s.app.panes.note_mut(id).unwrap();
    n.select_all();
    assert!(n.start_reading());
    s.frames(1);
}

/// Whether the reading is playing; `None` once it's closed.
fn playing(s: &TestApp, id: PaneId) -> Option<bool> {
    s.app.panes.note(id).unwrap().reading().map(|r| r.playing)
}

fn wpm(s: &TestApp, id: PaneId) -> u32 {
    s.app.panes.note(id).unwrap().reading().expect("reading").wpm
}

fn text(s: &TestApp, id: PaneId) -> String {
    s.app.panes.note(id).unwrap().text()
}

fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
}

/// Press and release `k` with `modifiers`, a frame each.
fn press(s: &mut TestApp, k: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        let mut input = s.input(vec![key(k, pressed, modifiers)]);
        input.modifiers = modifiers;
        s.frame_with(input);
    }
}

#[test]
fn a_tap_on_the_button_pauses_and_plays_with_the_keyboard_down() {
    let (mut s, _dir, id, c) = phone();
    assert!(frame(&mut s, vec![]), "the keyboard is up before");
    let before = text(&s, id);
    start(&mut s, id);
    assert_eq!(playing(&s, id), Some(true));

    let mut ime = tap(&mut s, c);
    assert_eq!(playing(&s, id), Some(false), "at once");
    ime |= wait(&mut s, DOUBLE_TAP + 0.05);
    assert_eq!(playing(&s, id), Some(false));
    ime |= tap(&mut s, c);
    assert_eq!(playing(&s, id), Some(true));
    ime |= wait(&mut s, 0.5);
    assert!(!ime, "the keyboard is never asked for");
    assert_eq!(text(&s, id), before);
}

#[test]
fn the_keyboard_comes_back_as_it_was() {
    let (mut s, _dir, id, c) = phone();
    start(&mut s, id);
    s.app.key_to_pane(Key::Escape, Modifiers::NONE);
    assert_eq!(playing(&s, id), None);
    wait(&mut s, 0.1);
    assert!(frame(&mut s, vec![]), "up again");
    tap(&mut s, c);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(!frame(&mut s, vec![]), "a tap puts it away");

    // Down before the reading: down after it.
    start(&mut s, id);
    tap(&mut s, c);
    s.app.key_to_pane(Key::Escape, Modifiers::NONE);
    wait(&mut s, 0.1);
    assert!(!frame(&mut s, vec![]));
    assert!(s.app.chrome.keyboard_button.hidden);
}

#[test]
fn a_double_tap_or_a_hold_arms_and_types_nothing() {
    let (mut s, _dir, id, c) = phone();
    let before = text(&s, id);
    start(&mut s, id);
    tap(&mut s, c);
    tap(&mut s, c);
    wait(&mut s, DOUBLE_TAP + 0.05);
    assert!(!s.app.chrome.keyboard_button.ctrl_armed);
    assert_eq!(playing(&s, id), Some(true), "paused and played again");

    frame(&mut s, vec![Event::PointerMoved(c), btn(c, true)]);
    wait(&mut s, 1.0);
    frame(&mut s, vec![btn(c, false), Event::PointerGone]);
    wait(&mut s, 0.5);
    assert_eq!(text(&s, id), before);
}

#[test]
fn dragging_up_and_down_changes_the_speed() {
    let (mut s, _dir, id, c) = phone();
    start(&mut s, id);
    assert_eq!(wpm(&s, id), 250);
    let flick = |s: &mut TestApp, by: f32| {
        frame(s, vec![Event::PointerMoved(c), btn(c, true)]);
        let to = c + Vec2::new(0.0, by);
        frame(s, vec![Event::PointerMoved(to)]);
        frame(s, vec![btn(to, false), Event::PointerGone]);
        wait(s, 0.5);
    };
    flick(&mut s, -30.0);
    let faster = wpm(&s, id);
    assert!(faster > 250, "{faster}");
    flick(&mut s, 30.0);
    flick(&mut s, 30.0);
    assert!(wpm(&s, id) < 250);
    // The speed is remembered between readings: put it back.
    flick(&mut s, -30.0);
    assert_eq!(wpm(&s, id), 250);
}

#[test]
fn a_full_circle_does_not_close_the_reading() {
    let (mut s, _dir, id, c) = phone();
    start(&mut s, id);
    let at = |turn: f32| c + Vec2::angled(std::f32::consts::TAU * turn) * 30.0;
    frame(&mut s, vec![Event::PointerMoved(c), btn(c, true)]);
    for i in 0..=72 {
        frame(&mut s, vec![Event::PointerMoved(at(i as f32 / 36.0))]);
    }
    frame(&mut s, vec![btn(at(0.0), false), Event::PointerGone]);
    wait(&mut s, 0.5);
    assert!(playing(&s, id).is_some());
}

#[test]
fn a_press_held_as_the_reading_closes_does_nothing() {
    let (mut s, _dir, id, c) = phone();
    start(&mut s, id);
    frame(&mut s, vec![Event::PointerMoved(c), btn(c, true)]);
    s.app.key_to_pane(Key::Escape, Modifiers::NONE);
    frame(&mut s, vec![]);
    frame(&mut s, vec![btn(c, false), Event::PointerGone]);
    wait(&mut s, DOUBLE_TAP + 0.1);
    assert_eq!(playing(&s, id), None);
    assert!(!s.app.chrome.keyboard_button.hidden, "not a tap on the keyboard button");
}

#[test]
fn space_plays_and_pauses_and_nothing_types_while_reading() {
    let (mut s, _dir, id) = note_window(DESKTOP, false);
    let before = text(&s, id);
    start(&mut s, id);
    for expected in [false, true] {
        s.frame(vec![key(Key::Space, true, Modifiers::NONE), Event::Text(" ".into())]);
        s.frame(vec![key(Key::Space, false, Modifiers::NONE)]);
        assert_eq!(playing(&s, id), Some(expected));
    }
    s.frame(vec![Event::Text("x".into())]);
    press(&mut s, Key::Backspace, Modifiers::NONE);
    press(&mut s, Key::Enter, Modifiers::NONE);
    press(&mut s, Key::Z, Modifiers::CTRL);
    s.frame(vec![Event::Paste("pasted".into())]);
    s.frame(vec![Event::Cut]);
    s.frames(2);
    assert_eq!(text(&s, id), before);
    assert!(playing(&s, id).is_some());

    press(&mut s, Key::Escape, Modifiers::NONE);
    assert_eq!(playing(&s, id), None);
    s.frame(vec![Event::Text("x".into())]);
    assert_ne!(text(&s, id), before);
}

#[test]
fn holding_space_pauses_once() {
    let (mut s, _dir, id) = note_window(DESKTOP, false);
    let before = text(&s, id);
    start(&mut s, id);
    // egui marks a press of a key already down as a repeat.
    for _ in 0..5 {
        s.frame(vec![key(Key::Space, true, Modifiers::NONE), Event::Text(" ".into())]);
        assert_eq!(playing(&s, id), Some(false));
    }
    s.frame(vec![key(Key::Space, false, Modifiers::NONE)]);
    s.frame(vec![key(Key::Space, true, Modifiers::NONE), Event::Text(" ".into())]);
    assert_eq!(playing(&s, id), Some(true));
    assert_eq!(text(&s, id), before);
}

#[test]
fn space_after_the_note_changed_on_disk_replaces_nothing() {
    let (mut s, dir, id) = note_window(DESKTOP, false);
    start(&mut s, id);
    let path = notes::notes_dir(dir.path()).join(s.app.panes.note(id).unwrap().file());
    let changed = format!("{NOTE}Someone else added this.\n");
    std::fs::write(&path, &changed).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while playing(&s, id).is_some() && Instant::now() < deadline {
        s.frames(1);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(playing(&s, id), None, "the change ended the reading");
    assert_eq!(text(&s, id), changed);
    s.frame(vec![key(Key::Space, true, Modifiers::NONE), Event::Text(" ".into())]);
    s.frame(vec![key(Key::Space, false, Modifiers::NONE)]);
    for line in changed.lines() {
        assert!(text(&s, id).contains(line), "lost {line:?}: {:?}", text(&s, id));
    }
}

#[test]
fn close_is_clear_of_the_round_button_in_the_right_half() {
    let (mut s, _dir, id, _) = phone();
    s.app.pending.push(Action::SplitPane(id, Axis::Horizontal));
    s.frames(2);
    let new = s.app.focused_pane().unwrap();
    s.app.pending.push(Action::SwapPanes(id, new));
    s.frames(2);
    s.app.focus_pane(id);
    wait(&mut s, 1.0);
    assert_eq!(s.app.focused_pane(), Some(id));
    start(&mut s, id);
    s.frames(2);
    let card = s.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("the note is shown").1;
    assert!(card.left() > PHONE.x * 0.4, "in the right half: {card:?}");
    let button = s.app.chrome.keyboard_button.rect.unwrap();
    let close = s.ctx.read_response(egui::Id::new(("note-reading", id)).with("close")).expect("Close").rect;
    assert!(!close.intersects(button), "{close:?} {button:?}");
    tap(&mut s, close.center());
    assert_eq!(playing(&s, id), None);
}

/// The mouse's edit menu over the note.
fn open_menu(s: &mut TestApp, id: PaneId) -> Vec<MenuItem> {
    s.app.open_edit_menu(id, MenuStyle::Mouse);
    s.frames(20);
    s.app.edit_menu_items().expect("a menu").to_vec()
}

/// Click `item` in the open menu (the buttons' widths follow their labels).
fn click_item(s: &mut TestApp, items: &[MenuItem], item: MenuItem) {
    let at = items.iter().position(|i| *i == item).unwrap_or_else(|| panic!("no {item:?} in {items:?}"));
    let rect = s.app.edit_menu_rect().expect("the menu takes taps");
    let weights: Vec<f32> = items.iter().map(|i| 41.0 + 6.5 * i.label().len() as f32).collect();
    // Too narrow for the labels: the buttons drop them and share the width.
    let weights = if weights.iter().sum::<f32>() * 0.9 > rect.width() { vec![1.0; items.len()] } else { weights };
    let before: f32 = weights[..at].iter().sum();
    let x = rect.left() + rect.width() * (before + weights[at] / 2.0) / weights.iter().sum::<f32>();
    let p = Pos2::new(x, rect.center().y);
    // The pointer is over the button a frame before it presses.
    s.frame(vec![Event::PointerMoved(p)]);
    s.click(p);
    s.frames(20);
}

#[test]
fn the_edit_menus_read_starts_a_reading() {
    let (mut s, _dir, id) = note_window(DESKTOP, false);
    // Nothing selected: a finger held low in the note, below its text.
    let card = s.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("the note is shown").1;
    let low = Pos2::new(card.center().x - 100.0, card.bottom() - 120.0);
    s.touch(0, TouchPhase::Start, low);
    s.frames(35);
    s.touch(0, TouchPhase::End, low);
    s.frames(20);
    let items = s.app.edit_menu_items().expect("a menu").to_vec();
    assert!(!items.contains(&MenuItem::Read), "nothing selected: {items:?}");
    press(&mut s, Key::Escape, Modifiers::NONE);
    s.frames(20);

    s.app.panes.note_mut(id).unwrap().select_all();
    let items = open_menu(&mut s, id);
    click_item(&mut s, &items, MenuItem::Read);
    assert_eq!(playing(&s, id), Some(true));
    assert!(s.app.edit_menu_items().is_none(), "the menu closed");
}
