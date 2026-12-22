//! Presses and clicks in a note pane that open, keep or hide its edit menu: long presses on
//! empty space, triple, right, shift clicks and double taps with the menu open, and a finger
//! down on the note, which hides the menu and, while selecting, switches no tab.

use egui::{Event, Modifiers, Pos2, TouchPhase, Vec2};

use crate::app::tests::input::edit_menu::{HOLD, note_window};
use crate::app::tests::{MENU_FADE_IN, TestApp};
use crate::pane::PaneId;
use crate::ui::overlays::edit_menu::{HEIGHT, MenuItem};

impl TestApp {
    /// A click at `p` with `button` and `modifiers`, then let the menu settle.
    fn click_with(&mut self, p: Pos2, button: egui::PointerButton, modifiers: Modifiers) {
        for pressed in [true, false] {
            let mut input = self.input(vec![Event::PointerMoved(p), Event::PointerButton { pos: p, button, pressed, modifiers }]);
            input.modifiers = modifiers;
            self.frame_with(input);
        }
        self.frames(MENU_FADE_IN);
    }

    /// Paste `text` as egui does, and the note's text then.
    fn pasted(&mut self, id: PaneId, text: &str) -> String {
        self.frame(vec![Event::Paste(text.into())]);
        self.app.panes.note(id).unwrap().text()
    }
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
    s.frames(MENU_FADE_IN);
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
    s.frames(MENU_FADE_IN);
    assert_eq!(s.note_selection(id).as_deref(), Some("alpha"));
    // The finger's size, and no Paste: a desktop's clipboard can't be read, only a mouse's
    // menu offers it unasked (and pastes by `RequestPaste`).
    assert_eq!(s.menu_rect().height(), HEIGHT);
    assert!(!s.menu().unwrap().contains(&MenuItem::Paste), "{:?}", s.menu());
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
    s.frames(MENU_FADE_IN);
    assert_eq!(s.app.edit_menu_rect(), None, "the menu showed under a finger");
    for k in 1..=5 {
        s.touch(0, TouchPhase::Move, from - Vec2::new(0.0, 12.0 * k as f32));
    }
    s.touch(0, TouchPhase::End, from - Vec2::new(0.0, 60.0));
    s.frames(MENU_FADE_IN);
    assert!(s.app.edit_menu_rect().is_some(), "the menu did not come back");

    // A slow tap elsewhere closes it, though it had faded out under the finger: also the menu
    // over empty space, which has no selection for the tap to clear.
    s.close_note_menu(id);
    s.long_press(Pos2::new(card.center().x - 100.0, card.bottom() - 120.0));
    assert!(s.menu().is_some());
    s.touch(0, TouchPhase::Start, from);
    s.frames(20);
    s.touch(0, TouchPhase::End, from);
    s.frames(MENU_FADE_IN);
    assert_eq!(s.menu(), None, "a slow tap left the menu up");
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
    s.frames(MENU_FADE_IN);
    assert_eq!(s.app.focused_pane(), Some(id), "the selection's drag switched tabs");

    // The same way with no hold is still a swipe.
    s.close_note_menu(id);
    s.frames(40);
    s.swipe(p, swiped, 5);
    s.frames(MENU_FADE_IN);
    assert_ne!(s.app.focused_pane(), Some(id), "a swipe over the note no longer switches tabs");
}
