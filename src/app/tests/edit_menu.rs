//! The floating edit menu over a terminal selection: a finger's or a mouse's selection gets
//! it (a right click on one too), unless `selection-menu = false`; Copy puts the selection on the clipboard and closes it; Open is offered for a
//! URL only; it sits inside the pane, above the selection or below it at the top; and a tap
//! elsewhere, typing or Escape closes it. A note pane has the same menu with the editor's
//! items (Cut, Copy, Paste, Select Line, Select All).

use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use egui::{Event, Key, Modifiers, OutputCommand, Pos2, Rect, TouchPhase, Vec2};

use std::time::{Duration, Instant};

use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use crate::app::input::edit_menu::note_menu_items;
use crate::app::tests::{DESKTOP, TempDir, TestApp};
use crate::app::workspace::panes::PaneRequest;
use crate::config::Config;
use crate::pane::{Axis, PaneId};
use crate::project_notes::Folder;
use crate::session::PaneKind;
use crate::ui::edit_menu::{GAP, HEIGHT, MenuItem};

/// Frames for a held finger to become a long press.
const HOLD: usize = 35;
/// Frames for the menu to fade in (its fade is 0.2s; a frame is 16ms).
const FADE_IN: usize = 20;

/// A config whose terminals run a program that prints nothing, in place of the shell. A
/// real shell's prompt comes whenever the shell is ready: on a slow machine (macOS CI) it
/// lands after a test has filled the screen and selected, and the output that scrolls or
/// overwrites the selected rows clears the selection under the test.
fn quiet() -> Config {
    Config { command: Some("sleep 3600".into()), ..Config::default() }
}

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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let cfg = Config { selection_menu: false, ..quiet() };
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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
    let mut s = TestApp::with_tabs(quiet(), DESKTOP, 1);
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

// ---- note panes

/// The note's words: the first line is "alpha beta gamma".
const NOTE: &str = "alpha beta gamma\nsecond line\n";

/// A window with a note pane (focused, loaded) holding [`NOTE`], and its folder.
fn note_window() -> (TestApp, TempDir, PaneId) {
    let mut s = TestApp::new(quiet(), Vec2::new(1400.0, 800.0));
    s.frames(1);
    let shell = s.app.focused_pane().unwrap();
    s.app.split_agents(&s.ctx, shell, Axis::Horizontal);
    let agents = s.app.panes.ids(PaneKind::Agents).next().unwrap();
    let dir = TempDir::new("edit-menu-notes");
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
    s.frames(5);
    (s, dir, id)
}

impl TestApp {
    fn note_card(&self, id: PaneId) -> Rect {
        self.app.frame.card_rects.iter().find(|(p, _)| *p == id).expect("the note is shown").1
    }

    fn note_selection(&self, id: PaneId) -> Option<String> {
        self.app.panes.note(id).unwrap().selection_text()
    }

    /// A point on the word "alpha" of the note's first line (found by holding a finger at
    /// places until it takes that word), with the menu closed again.
    fn on_alpha(&mut self, id: PaneId) -> Pos2 {
        let card = self.note_card(id);
        let column = card.center().x - 340.0;
        for x in [column + 8.0, card.left() + 36.0] {
            let mut y = card.top() + 14.0;
            while y < card.top() + 140.0 {
                let p = Pos2::new(x, y);
                self.long_press(p);
                let found = self.note_selection(id).as_deref() == Some("alpha");
                self.close_note_menu(id);
                if found {
                    return p;
                }
                y += 10.0;
            }
        }
        panic!("no place in the note holds its first word");
    }

    /// Escape: closes the menu and clears what it was over.
    fn close_note_menu(&mut self, id: PaneId) {
        let key = |pressed| Event::Key { key: Key::Escape, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
        self.frame(vec![key(true), key(false)]);
        self.frames(FADE_IN);
        assert_eq!(self.menu(), None);
        assert_eq!(self.note_selection(id), None);
    }

    /// Tap `item` in the open menu (the buttons' widths follow their labels), with a finger or
    /// the mouse; the text each frame put on the clipboard, and whether one asked to paste.
    fn tap_item(&mut self, item: MenuItem, finger: bool) -> (Vec<String>, bool) {
        let items = self.menu().expect("a menu");
        let rect = self.menu_rect();
        // A finger's buttons are wider than a mouse's.
        let (room, per_char) = if finger { (54.0, 7.0) } else { (41.0, 6.5) };
        let weights: Vec<f32> = items.iter().map(|i| room + per_char * i.label().len() as f32).collect();
        // Too narrow for the labels: the buttons drop them and share the width.
        let weights: Vec<f32> = if weights.iter().sum::<f32>() * 0.9 > rect.width() { vec![1.0; items.len()] } else { weights };
        let at = items.iter().position(|i| *i == item).unwrap_or_else(|| panic!("no {item:?} in {items:?}"));
        let before: f32 = weights[..at].iter().sum();
        let x = rect.left() + rect.width() * (before + weights[at] / 2.0) / weights.iter().sum::<f32>();
        let p = Pos2::new(x, rect.center().y);
        let (mut copied, mut pasted) = (Vec::new(), false);
        // The pointer is over the button a frame before it presses.
        self.frame(vec![Event::PointerMoved(p)]);
        for pressed in [true, false] {
            let mut events = vec![Event::PointerMoved(p), crate::app::tests::btn(p, pressed)];
            if finger {
                let phase = if pressed { TouchPhase::Start } else { TouchPhase::End };
                events.insert(0, Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: p, force: None });
            }
            let out = self.frame(events);
            copied.extend(copies(&out));
            pasted |= asks_to_paste(&out);
        }
        for _ in 0..FADE_IN {
            let out = self.frame(Vec::new());
            copied.extend(copies(&out));
            pasted |= asks_to_paste(&out);
        }
        (copied, pasted)
    }
}

/// Whether a frame asked the window for the clipboard's text.
fn asks_to_paste(out: &egui::FullOutput) -> bool {
    out.viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::RequestPaste)))
}

#[test]
fn the_note_menu_offers_what_applies() {
    use MenuItem::*;
    assert_eq!(note_menu_items(true, true), [Cut, Copy, Paste, Read, SelectLine, SelectAll]);
    assert_eq!(note_menu_items(true, false), [Cut, Copy, Read, SelectLine, SelectAll]);
    assert_eq!(note_menu_items(false, true), [Paste, SelectAll]);
    assert_eq!(note_menu_items(false, false), [SelectAll]);
}

#[test]
fn a_long_press_in_a_note_selects_a_word_and_lifting_shows_the_menu() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.touch(0, TouchPhase::Start, p);
    s.frames(HOLD);
    assert_eq!(s.menu(), None, "the menu came before the finger lifted");
    s.touch(0, TouchPhase::End, p);
    s.frames(FADE_IN);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"));
    let items = s.menu().expect("no menu after the long press");
    for item in [MenuItem::Cut, MenuItem::Copy, MenuItem::SelectLine, MenuItem::SelectAll] {
        assert!(items.contains(&item), "no {item:?} in {items:?}");
    }
}

#[test]
fn dragging_on_after_a_long_press_extends_the_selection_by_words() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.touch(0, TouchPhase::Start, p);
    s.frames(HOLD);
    // "beta" is a word and a space further on.
    for k in 1..=10 {
        s.touch(0, TouchPhase::Move, p + Vec2::new(8.0 * k as f32, 0.0));
    }
    let end = p + Vec2::new(80.0, 0.0);
    s.touch(0, TouchPhase::End, end);
    s.frames(FADE_IN);
    let text = s.note_selection(id).expect("a selection");
    assert!(text.starts_with("alpha b"), "{text:?}");
    assert!(s.menu().is_some());
}

#[test]
fn cut_removes_the_word_and_puts_it_on_the_clipboard() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.long_press(p);
    let (copied, _) = s.tap_item(MenuItem::Cut, true);
    assert_eq!(copied, ["alpha"]);
    let text = s.app.panes.note(id).unwrap().text();
    assert!(text.contains("\n beta gamma\nsecond line"), "{text:?}");
    assert_eq!(s.menu(), None);
}

#[test]
fn a_mouse_menu_pastes_what_egui_reads_into_the_note() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.click(p);
    s.click(p);
    s.frames(FADE_IN);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"), "a double click takes the word");
    assert!(s.menu().is_some_and(|m| m.contains(&MenuItem::Paste)), "{:?}", s.menu());
    let (_, asked) = s.tap_item(MenuItem::Paste, false);
    assert!(asked, "Paste didn't ask for the clipboard");
    s.frame(vec![Event::Paste("one".into())]);
    let text = s.app.panes.note(id).unwrap().text();
    assert!(text.contains("\none beta gamma\nsecond line"), "{text:?}");
}

#[test]
fn select_line_takes_the_caret_line_and_the_menu_stays() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.long_press(p);
    s.tap_item(MenuItem::SelectLine, true);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha beta gamma"));
    assert!(s.menu().is_some_and(|m| m.contains(&MenuItem::Copy)), "the menu went away");
}

#[test]
fn select_all_then_copy_copies_the_whole_note() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.long_press(p);
    s.tap_item(MenuItem::SelectAll, true);
    let all = s.app.panes.note(id).unwrap().text();
    assert_eq!(s.note_selection(id), Some(all.clone()));
    let (copied, _) = s.tap_item(MenuItem::Copy, true);
    assert_eq!(copied, [all]);
    assert_eq!(s.menu(), None);
}

#[test]
fn a_tap_elsewhere_or_escape_closes_a_notes_menu() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    let card = s.note_card(id);
    s.long_press(p);
    assert!(s.menu().is_some());
    s.tap(Pos2::new(card.center().x, card.bottom() - 40.0));
    s.frames(FADE_IN);
    assert_eq!(s.menu(), None, "a tap elsewhere left the menu up");
    assert_eq!(s.note_selection(id), None);

    s.long_press(p);
    assert!(s.menu().is_some());
    s.close_note_menu(id);

    s.long_press(p);
    assert!(s.menu().is_some());
    s.frame(vec![Event::Text("x".into())]);
    assert_eq!(s.menu(), None, "typing left the menu up");
}

#[test]
fn a_long_press_on_empty_space_selects_nothing_and_offers_select_all() {
    let (mut s, _dir, id) = note_window();
    let card = s.note_card(id);
    s.long_press(Pos2::new(card.center().x - 100.0, card.bottom() - 120.0));
    assert_eq!(s.note_selection(id), None);
    let items = s.menu().expect("no menu on empty space");
    assert!(items.contains(&MenuItem::SelectAll), "{items:?}");
    assert!(!items.contains(&MenuItem::Copy), "{items:?}");
}

impl TestApp {
    /// A click at `p` with `button` and `modifiers`, then let the menu settle.
    fn click_with(&mut self, p: Pos2, button: egui::PointerButton, modifiers: Modifiers) {
        for pressed in [true, false] {
            let mut input = self.input(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button, pressed, modifiers }]);
            input.modifiers = modifiers;
            self.frame_with(input);
        }
        self.frames(FADE_IN);
    }

    /// Paste `text` as egui does, and the note's text then.
    fn pasted(&mut self, id: PaneId, text: &str) -> String {
        self.frame(vec![Event::Paste(text.into())]);
        self.app.panes.note(id).unwrap().text()
    }
}

#[test]
fn a_long_press_on_a_blank_line_offers_select_all_and_pastes_there() {
    let (mut s, _dir, id) = note_window();
    // The blank line between the title and the first words.
    let p = s.on_alpha(id) - Vec2::new(0.0, 22.0);
    s.long_press(p);
    assert_eq!(s.note_selection(id), None);
    assert_eq!(s.menu(), Some(vec![MenuItem::SelectAll]));
    let text = s.pasted(id, "here");
    assert!(text.contains("# Plan\nhere\nalpha beta gamma"), "{text:?}");
}

#[test]
fn a_long_press_on_an_empty_notes_only_line_offers_select_all() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    let n = s.app.panes.note_mut(id).unwrap();
    n.select_all();
    n.cut_selection();
    s.frames(3);
    let card = s.note_card(id);
    // The only line is where the title was, above the words the pane had.
    s.long_press(Pos2::new(p.x, p.y - 44.0).max(card.min));
    assert_eq!(s.menu(), Some(vec![MenuItem::SelectAll]));
}

#[test]
fn a_paste_after_a_long_press_below_the_text_goes_to_the_end() {
    let (mut s, _dir, id) = note_window();
    let card = s.note_card(id);
    s.long_press(Pos2::new(card.center().x - 100.0, card.bottom() - 120.0));
    let text = s.pasted(id, "here");
    assert!(text.ends_with("second line\nhere"), "{text:?}");
}

#[test]
fn a_triple_click_with_the_menu_open_takes_the_line() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.click(p);
    s.click(p);
    assert!(s.menu().is_some(), "the double click's menu");
    s.click(p);
    s.frames(FADE_IN);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha beta gamma"));
    assert!(s.menu().is_some());
}

#[test]
fn a_right_click_on_the_selection_with_the_menu_open_keeps_both() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.long_press(p);
    // As on a terminal, the press alone closes the menu that is up, and keeps the selection.
    s.frame(vec![
        Event::PointerMoved(p),
        Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE },
    ]);
    assert_eq!(s.menu(), None, "the menu stayed under the press");
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"));
    s.click_with(p, egui::PointerButton::Secondary, Modifiers::NONE);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"));
    assert!(s.menu().is_some_and(|m| m.contains(&MenuItem::Paste)), "the mouse's menu: {:?}", s.menu());
}

#[test]
fn a_shift_click_with_the_menu_open_extends_and_shows_it_again() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.click(p);
    s.click(p);
    s.frames(40);
    s.click_with(p + Vec2::new(70.0, 0.0), egui::PointerButton::Primary, Modifiers::SHIFT);
    let text = s.note_selection(id).expect("a selection");
    assert!(text.starts_with("alpha b"), "{text:?}");
    assert!(s.menu().is_some());
}

#[test]
fn a_double_tap_opens_the_fingers_menu() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.frames(40);
    s.tap(p);
    s.tap(p);
    s.frames(FADE_IN);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"));
    // The finger's size, and no Paste: a desktop's clipboard can't be read, only a mouse's
    // menu offers it unasked (and pastes by `RequestPaste`).
    assert_eq!(s.menu_rect().height(), HEIGHT);
    assert!(!s.menu().unwrap().contains(&MenuItem::Paste), "{:?}", s.menu());
}

#[test]
fn a_mouse_menus_last_button_selects_all() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.click(p);
    s.click(p);
    s.frames(FADE_IN);
    s.tap_item(MenuItem::SelectAll, false);
    assert_eq!(s.note_selection(id), Some(s.app.panes.note(id).unwrap().text()));
}

#[test]
fn a_notes_menu_hides_while_a_finger_is_down_on_the_note() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    let card = s.note_card(id);
    s.long_press(p);
    assert!(s.app.edit_menu_rect().is_some());

    // A scroll: the menu is away while the finger is down, and back once it lifts.
    let from = Pos2::new(card.center().x, card.bottom() - 100.0);
    s.touch(0, TouchPhase::Start, from);
    s.frames(FADE_IN);
    assert_eq!(s.app.edit_menu_rect(), None, "the menu showed under a finger");
    for k in 1..=5 {
        s.touch(0, TouchPhase::Move, from - Vec2::new(0.0, 12.0 * k as f32));
    }
    s.touch(0, TouchPhase::End, from - Vec2::new(0.0, 60.0));
    s.frames(FADE_IN);
    assert!(s.app.edit_menu_rect().is_some(), "the menu did not come back");

    // A slow tap elsewhere closes it, though it had faded out under the finger: also the menu
    // over empty space, which has no selection for the tap to clear.
    s.close_note_menu(id);
    s.long_press(Pos2::new(card.center().x - 100.0, card.bottom() - 120.0));
    assert!(s.menu().is_some());
    s.touch(0, TouchPhase::Start, from);
    s.frames(20);
    s.touch(0, TouchPhase::End, from);
    s.frames(FADE_IN);
    assert_eq!(s.menu(), None, "a slow tap left the menu up");
}

#[test]
fn an_on_screen_keyboards_enter_and_backspace_close_a_notes_menu() {
    let (mut s, _dir, id) = note_window();
    let blank = s.on_alpha(id) - Vec2::new(0.0, 22.0);
    // What a phone's keyboard sends goes to `key_to_pane`, not through a key event.
    for key in [Key::Enter, Key::Backspace] {
        s.long_press(blank);
        assert!(s.menu().is_some(), "no menu for {key:?}");
        s.app.key_to_pane(key, Modifiers::NONE);
        assert_eq!(s.menu(), None, "{key:?} left the menu up");
        s.frames(FADE_IN);
    }
    s.long_press(blank);
    s.frame(vec![Event::Ime(egui::ImeEvent::Commit("x".into()))]);
    assert_eq!(s.menu(), None, "an IME commit left the menu up");
}

#[test]
fn selecting_in_a_note_by_finger_switches_no_tab_on_lift() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    let swiped = p + Vec2::new(200.0, 0.0);
    // Held only until the word is taken, then dragged sideways at once.
    s.touch(0, TouchPhase::Start, p);
    for _ in 0..HOLD {
        if s.note_selection(id).is_some() {
            break;
        }
        s.frames(1);
    }
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"));
    for k in 1..=5 {
        s.touch(0, TouchPhase::Move, p + (swiped - p) * (k as f32 / 5.0));
    }
    s.touch(0, TouchPhase::End, swiped);
    s.frames(FADE_IN);
    assert_eq!(s.app.focused_pane(), Some(id), "the selection's drag switched tabs");

    // The same way with no hold is still a swipe.
    s.close_note_menu(id);
    s.frames(40);
    s.swipe(p, swiped, 5);
    s.frames(FADE_IN);
    assert_ne!(s.app.focused_pane(), Some(id), "a swipe over the note no longer switches tabs");
}
