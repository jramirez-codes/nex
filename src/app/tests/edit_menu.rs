//! The floating edit menu over a terminal selection: a finger's or a mouse's selection gets
//! it (a right click on one too), unless `selection-menu = false`; Copy puts the selection on the clipboard and closes it; Open is offered for a
//! URL only; it sits inside the pane, above the selection or below it at the top; and a tap
//! elsewhere, typing or Escape closes it.

use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use egui::{Event, Key, Modifiers, OutputCommand, Pos2, Rect, TouchPhase, Vec2};

use crate::app::tests::{DESKTOP, TestApp};
use crate::config::Config;
use crate::pane::PaneId;
use crate::ui::edit_menu::{GAP, MenuItem};

/// Frames for a held finger to become a long press.
const HOLD: usize = 35;
/// Frames for the menu to fade in (its fade is 0.2s; a frame is 16ms).
const FADE_IN: usize = 20;

impl TestApp {
    /// Clear terminal `id` and fill every row with `line`.
    fn fill_with(&mut self, id: PaneId, line: &str) {
        let rows: String = (0..60).map(|_| format!("{line}\r\n")).collect();
        let t = &self.app.panes.terminal(id).unwrap();
        let mut term = t.term.lock();
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut *term, format!("\x1b[2J\x1b[H{rows}").as_bytes());
    }

    /// Hold a finger at `p` until it selects, lift it, and let the menu fade in.
    fn long_press(&mut self, p: Pos2) {
        self.touch(0, TouchPhase::Start, p);
        self.frames(HOLD);
        self.touch(0, TouchPhase::End, p);
        self.frames(FADE_IN);
    }

    fn menu(&self) -> Option<Vec<MenuItem>> {
        self.app.edit_menu_items().map(<[MenuItem]>::to_vec)
    }

    fn menu_rect(&self) -> Rect {
        self.app.edit_menu_rect().expect("the menu takes no taps")
    }

    fn has_selection(&self, id: PaneId) -> bool {
        self.app.panes.terminal(id).unwrap().term.lock().selection.is_some()
    }
}

#[test]
fn a_touch_selection_shows_the_menu() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world from a terminal");
    s.long_press(Pos2::new(r.left() + 20.0, r.center().y));
    assert!(s.has_selection(id), "the long press didn't select");
    let items = s.menu().expect("no menu after a touch selection");
    assert_eq!(items.first(), Some(&MenuItem::Copy), "{items:?}");
    assert!(items.len() <= crate::ui::edit_menu::MAX_ITEMS);
}

#[test]
fn a_mouse_selection_shows_the_menu_too_and_a_plain_click_doesnt() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world from a terminal");
    let p = Pos2::new(r.left() + 20.0, r.center().y);

    s.click(p);
    s.frames(FADE_IN);
    assert_eq!(s.menu(), None, "a plain click got the menu");

    s.drag(p, p + Vec2::new(120.0, 0.0), 6, 2);
    s.frames(FADE_IN);
    assert!(s.has_selection(id), "the drag didn't select");
    assert_eq!(s.menu().as_ref().and_then(|m| m.first()), Some(&MenuItem::Copy), "no menu after a mouse drag");
    let rect = s.menu_rect();
    assert!(rect.height() < 40.0, "the mouse menu should be the smaller one: {rect:?}");

    // A click elsewhere closes it.
    s.click(Pos2::new(r.right() - 40.0, r.bottom() - 40.0));
    s.frames(FADE_IN);
    assert_eq!(s.menu(), None, "a click elsewhere left the menu up");
}

#[test]
fn a_double_click_word_shows_the_menu() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world from a terminal");
    let p = Pos2::new(r.left() + 20.0, r.center().y);
    s.click(p);
    s.click(p);
    s.frames(FADE_IN);
    assert!(s.has_selection(id), "the double click didn't select");
    assert!(s.menu().is_some(), "no menu after a double click");
}

#[test]
fn a_right_click_on_a_selection_opens_the_menu() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world from a terminal");
    let p = Pos2::new(r.left() + 20.0, r.center().y);
    s.drag(p, p + Vec2::new(120.0, 0.0), 6, 2);
    s.frames(FADE_IN);
    let key = |pressed| Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    s.frame(vec![key(true), key(false)]);
    s.frames(FADE_IN);
    assert_eq!(s.menu(), None, "Escape left the menu up");

    // Escape cleared that selection; select again, close the menu by typing, then right-click.
    s.drag(p, p + Vec2::new(120.0, 0.0), 6, 2);
    s.frames(FADE_IN);
    s.app.close_edit_menu(false);
    s.frames(FADE_IN);
    assert!(s.has_selection(id) && s.menu().is_none());
    let at = p + Vec2::new(40.0, 0.0);
    s.frame(vec![Event::PointerMoved(at), right(at, true)]);
    s.frame(vec![right(at, false)]);
    s.frames(FADE_IN);
    assert!(s.menu().is_some(), "a right click on the selection didn't open the menu");
}

fn right(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE }
}

#[test]
fn selection_menu_off_shows_nothing_for_mouse_or_finger() {
    let cfg = Config { selection_menu: false, ..Config::default() };
    let mut s = TestApp::with_tabs(cfg, DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world from a terminal");
    let p = Pos2::new(r.left() + 20.0, r.center().y);
    s.drag(p, p + Vec2::new(120.0, 0.0), 6, 2);
    s.frames(FADE_IN);
    assert!(s.has_selection(id));
    assert_eq!(s.menu(), None, "selection-menu = false, but a mouse selection got the menu");
    s.long_press(p);
    assert_eq!(s.menu(), None, "selection-menu = false, but a touch selection got the menu");
}

#[test]
fn copy_puts_the_selection_on_the_clipboard_and_closes_the_menu() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world");
    s.long_press(Pos2::new(r.left() + 10.0, r.center().y));
    let rect = s.menu_rect();
    assert_eq!(s.menu().unwrap()[0], MenuItem::Copy);

    // Copy is the left-most button.
    let at = Pos2::new(rect.left() + 20.0, rect.center().y);
    let mut copied = Vec::new();
    for (phase, pressed) in [(TouchPhase::Start, true), (TouchPhase::End, false)] {
        let touch = Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None };
        let out = s.frame(vec![touch, Event::PointerMoved(at), crate::app::tests::btn(at, pressed)]);
        copied.extend(copies(&out));
    }
    s.frames(3);
    assert_eq!(copied, ["hello"], "Copy didn't copy the word");
    assert_eq!(s.menu(), None, "the menu stayed after Copy");
    assert!(!s.has_selection(id), "Copy should clear the selection");
    assert!(s.app.chrome.toast.as_ref().is_some_and(|t| t.text().starts_with("Copied")));
}

/// The text a frame put on the clipboard.
fn copies(out: &egui::FullOutput) -> Vec<String> {
    out.platform_output.commands.iter().filter_map(|c| if let OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect()
}

#[test]
fn open_is_offered_for_a_url_only() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    let p = Pos2::new(r.left() + 60.0, r.center().y);

    s.fill_with(id, "https://example.com/some/page");
    s.long_press(p);
    let items = s.menu().expect("no menu over the URL");
    assert!(items.contains(&MenuItem::Open), "no Open for a URL: {items:?}");

    s.app.close_edit_menu(true);
    s.frames(FADE_IN);
    s.fill_with(id, "plainword plainword plainword");
    s.long_press(p);
    let items = s.menu().expect("no menu over the word");
    assert!(!items.contains(&MenuItem::Open), "Open for a plain word: {items:?}");
}

#[test]
fn the_menu_sits_inside_the_pane_above_the_selection_or_below_it_at_the_top() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world");
    let row = s.app.pane_metrics(id).height;

    // In the middle: above the pressed row.
    let p = Pos2::new(r.left() + 10.0, r.center().y);
    s.long_press(p);
    let rect = s.menu_rect();
    assert!(r.contains_rect(rect), "{rect:?} outside the pane {r:?}");
    assert!(rect.bottom() <= p.y - row / 2.0 + 1.0, "not above the selection: {rect:?}, pressed at {p:?}");
    s.app.close_edit_menu(true);
    s.frames(FADE_IN);

    // On the top row there's no room above: below it.
    let p = Pos2::new(r.left() + 10.0, r.top() + row / 2.0);
    s.long_press(p);
    let rect = s.menu_rect();
    assert!(r.contains_rect(rect), "{rect:?} outside the pane {r:?}");
    assert!(rect.top() >= r.top() + row + GAP - 1.0, "not below the top row: {rect:?}");
}

#[test]
fn a_tap_elsewhere_closes_the_menu() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world");
    s.long_press(Pos2::new(r.left() + 10.0, r.center().y));
    assert!(s.menu().is_some());

    s.tap(Pos2::new(r.right() - 40.0, r.bottom() - 40.0));
    s.frames(FADE_IN);
    assert_eq!(s.menu(), None, "a tap elsewhere left the menu up");
    assert!(s.app.edit_menu_rect().is_none(), "a closed menu still takes taps");
    assert!(!s.has_selection(id));
}

#[test]
fn typing_or_escape_closes_the_menu() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world");
    let p = Pos2::new(r.left() + 10.0, r.center().y);

    s.long_press(p);
    assert!(s.menu().is_some());
    s.frame(vec![Event::Text("x".into())]);
    assert_eq!(s.menu(), None, "typing left the menu up");

    s.frames(FADE_IN);
    s.long_press(p);
    assert!(s.menu().is_some());
    let key = |pressed| Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    s.frame(vec![key(true), key(false)]);
    assert_eq!(s.menu(), None, "Escape left the menu up");
    assert!(!s.has_selection(id), "Escape should clear the selection");
}

#[test]
fn select_all_keeps_the_menu_up_for_copy() {
    let mut s = TestApp::with_tabs(Config::default(), DESKTOP, 1);
    let (id, r) = s.terminal();
    s.fill_with(id, "hello world");
    s.long_press(Pos2::new(r.left() + 10.0, r.center().y));
    let items = s.menu().unwrap();
    let Some(i) = items.iter().position(|&it| it == MenuItem::SelectAll) else { panic!("no Select All: {items:?}") };

    // Buttons share the width only roughly; find Select All by stepping across the menu.
    let rect = s.menu_rect();
    let at = Pos2::new(rect.left() + rect.width() * (i as f32 + 0.5) / items.len() as f32, rect.center().y);
    s.touch(0, TouchPhase::Start, at);
    s.touch(0, TouchPhase::End, at);
    s.frames(FADE_IN);
    let text = s.app.panes.terminal(id).unwrap().selection_text().unwrap_or_default();
    assert!(text.lines().count() > 10, "Select All selected {} lines", text.lines().count());
    let items = s.menu().expect("the menu went away after Select All");
    assert_eq!(items[0], MenuItem::Copy);
}
