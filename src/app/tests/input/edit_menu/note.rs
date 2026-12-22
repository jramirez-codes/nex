//! The edit menu in a note pane: it has the editor's items (Cut, Copy, Paste, Select Line,
//! Select All), offers those that apply, and each does its work; a long press selects a word,
//! and a tap elsewhere, typing, Escape or an on-screen keyboard closes the menu.

use egui::{Event, Key, Modifiers, Pos2, TouchPhase, Vec2};

use crate::app::input::edit_menu::note_menu_items;
use crate::app::tests::input::edit_menu::{HOLD, copies, note_window};
use crate::app::tests::{MENU_FADE_IN, TestApp};
use crate::ui::overlays::edit_menu::MenuItem;

impl TestApp {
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
        for _ in 0..MENU_FADE_IN {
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
    s.frames(MENU_FADE_IN);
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
    s.frames(MENU_FADE_IN);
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
    s.frames(MENU_FADE_IN);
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
    s.frames(MENU_FADE_IN);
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
fn a_mouse_menus_last_button_selects_all() {
    let (mut s, _dir, id) = note_window();
    let p = s.on_alpha(id);
    s.click(p);
    s.click(p);
    s.frames(MENU_FADE_IN);
    s.tap_item(MenuItem::SelectAll, false);
    assert_eq!(s.note_selection(id), Some(s.app.panes.note(id).unwrap().text()));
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
        s.frames(MENU_FADE_IN);
    }
    s.long_press(blank);
    s.frame(vec![Event::Ime(egui::ImeEvent::Commit("x".into()))]);
    assert_eq!(s.menu(), None, "an IME commit left the menu up");
}
