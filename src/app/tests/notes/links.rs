//! Links in a note, in the whole app: what is clicked or tapped reaches the browser.

use std::cell::RefCell;

use egui::{Event, Modifiers, Pos2, Shape, TouchPhase, Vec2};

use crate::app::tests::{DESKTOP, PHONE, TempDir, TestApp, btn, quiet_shell};
use crate::pane::PaneId;

const NOTE: &str = "First line.\n\n[the page](https://a.example/page)\n\nhttps://a.example/bare\n\nLast line.\n";

thread_local! {
    static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The addresses opened since the last call.
fn opened() -> Vec<String> {
    OPENED.with(RefCell::take)
}

/// A window showing [`NOTE`], where a link opened is recorded instead of starting the browser.
fn note_window(screen: Vec2) -> (TestApp, TempDir, PaneId) {
    let mut s = TestApp::new(quiet_shell(), screen);
    opened();
    s.app.input.open_link = |uri| OPENED.with(|o| o.borrow_mut().push(uri.to_string_lossy().into_owned()));
    let agents = s.split_agents_beside_shell();
    let (dir, id) = s.open_new_note(agents, "note-links", NOTE);
    s.frames(30);
    (s, dir, id)
}

/// A point on the line of the note drawn as `text`.
fn on(s: &mut TestApp, text: &str) -> Pos2 {
    let drawn = s.frame(vec![]).shapes.into_iter().find_map(|c| match c.shape {
        Shape::Text(t) if t.galley.text() == text => Some(t.pos + Vec2::new(12.0, t.galley.size().y / 2.0)),
        _ => None,
    });
    drawn.unwrap_or_else(|| panic!("{text:?} isn't drawn"))
}

/// Hold a finger at `at` until it selects, lift it, and let the menu show.
fn long_press(s: &mut TestApp, at: Pos2) {
    s.touch(0, TouchPhase::Start, at);
    s.frames(60);
    s.touch(0, TouchPhase::End, at);
    s.frames(30);
}

fn click(s: &mut TestApp, at: Pos2, modifiers: Modifiers) {
    for events in [vec![Event::PointerMoved(at)], vec![btn(at, true)], vec![btn(at, false)]] {
        let mut input = s.input(events);
        input.modifiers = modifiers;
        s.frame_with(input);
    }
    // (The next click is no double click.)
    s.frames(60);
}

#[test]
fn ctrl_click_opens_a_notes_links_in_the_browser_and_a_plain_click_does_not() {
    let (mut s, _dir, id) = note_window(DESKTOP);
    for (text, address) in [("the page", "https://a.example/page"), ("https://a.example/bare", "https://a.example/bare")] {
        let at = on(&mut s, text);
        click(&mut s, at, Modifiers::COMMAND);
        assert_eq!(opened(), [address]);
    }
    let at = on(&mut s, "Last line.");
    click(&mut s, at, Modifiers::COMMAND);
    let at = on(&mut s, "the page");
    click(&mut s, at, Modifiers::NONE);
    assert!(opened().is_empty());
    assert_eq!(s.app.panes.note(id).unwrap().text(), format!("# Plan\n\n{NOTE}"), "nothing was edited");
}

/// On a phone, as with a mouse, a link opens by Ctrl+click: Ctrl armed on the keyboard button,
/// then a tap, which uses the Ctrl up (as on a terminal's link). A plain tap opens nothing.
#[test]
fn a_ctrl_tap_opens_a_notes_links_on_a_phone_and_a_plain_tap_does_not() {
    let (mut s, _dir, id) = note_window(PHONE);
    let links = [("the page", "https://a.example/page"), ("https://a.example/bare", "https://a.example/bare")];
    for (text, address) in links {
        s.app.chrome.keyboard_button.ctrl_armed = true;
        let at = on(&mut s, text);
        s.tap(at);
        s.frames(60);
        assert_eq!(opened(), [address]);
        assert!(!s.app.chrome.keyboard_button.ctrl_armed, "opening a link should use up Ctrl");
    }
    s.app.chrome.keyboard_button.ctrl_armed = true;
    let at = on(&mut s, "Last line.");
    s.tap(at);
    assert!(s.app.chrome.keyboard_button.ctrl_armed, "a tap off a link keeps Ctrl");
    s.app.chrome.keyboard_button.ctrl_armed = false;
    // (Where each link is, before a tap shows a line's markdown.)
    let spots: Vec<Pos2> = links.iter().map(|(text, _)| on(&mut s, text)).collect();
    for at in spots {
        s.tap(at);
        s.frames(60);
        assert!(opened().is_empty(), "a plain tap opens nothing");
    }
    assert!(opened().is_empty());
    assert_eq!(s.app.panes.note(id).unwrap().text(), format!("# Plan\n\n{NOTE}"), "nothing was edited");
}

#[test]
fn a_tap_on_a_link_with_the_edit_menu_up_only_closes_the_menu() {
    let (mut s, _dir, id) = note_window(PHONE);
    let last = on(&mut s, "Last line.");
    long_press(&mut s, last);
    assert!(s.app.edit_menu_rect().is_some(), "the menu shows");
    s.app.chrome.keyboard_button.ctrl_armed = true;

    let link = on(&mut s, "the page");
    assert!(!s.app.edit_menu_rect().unwrap().contains(link), "the link is clear of the menu");
    s.tap(link);
    s.frames(60);
    assert!(opened().is_empty());
    assert_eq!(s.app.edit_menu_items(), None);
    assert_eq!(s.app.panes.note(id).unwrap().copy(), None, "nothing is left selected");

    let link = on(&mut s, "[the page](https://a.example/page)");
    s.tap(link);
    assert_eq!(opened(), ["https://a.example/page"]);
}

#[test]
fn a_link_opens_after_the_menu_of_a_long_press_on_an_empty_place_is_closed() {
    let (mut s, _dir, id) = note_window(PHONE);
    let last = on(&mut s, "Last line.");
    long_press(&mut s, last + Vec2::new(0.0, 150.0));
    assert!(s.app.edit_menu_rect().is_some(), "the menu shows");
    assert_eq!(s.app.panes.note(id).unwrap().copy(), None, "over nothing");

    s.tap(last);
    s.frames(60);
    assert_eq!(s.app.edit_menu_items(), None);
    assert!(opened().is_empty());
    let link = on(&mut s, "the page");
    s.app.chrome.keyboard_button.ctrl_armed = true;
    s.tap(link);
    assert_eq!(opened(), ["https://a.example/page"]);
}

/// A finger's tap as it comes at 60 Hz: down, a few moves as it rolls 8 points, and up there. egui
/// calls that a drag, but nothing scrolls or swipes for it.
#[test]
fn a_tap_that_rolls_opens_a_notes_links_on_a_phone() {
    let (mut s, _dir, id) = note_window(PHONE);
    for (text, address) in [("the page", "https://a.example/page"), ("https://a.example/bare", "https://a.example/bare")] {
        s.app.chrome.keyboard_button.ctrl_armed = true;
        let at = on(&mut s, text);
        s.swipe(at, at + Vec2::new(4.0, 7.0), 6);
        s.frames(60);
        assert_eq!(opened(), [address]);
    }
    s.app.chrome.keyboard_button.ctrl_armed = true;
    let at = on(&mut s, "the page");
    s.swipe(at, at + Vec2::new(0.0, 40.0), 6);
    s.frames(60);
    assert!(opened().is_empty(), "a scroll");
    assert_eq!(s.app.panes.note(id).unwrap().text(), format!("# Plan\n\n{NOTE}"), "nothing was edited");
}

#[test]
fn ctrl_click_opens_a_cells_link_with_the_caret_in_the_table() {
    let mut s = TestApp::new(quiet_shell(), DESKTOP);
    opened();
    s.app.input.open_link = |uri| OPENED.with(|o| o.borrow_mut().push(uri.to_string_lossy().into_owned()));
    let agents = s.split_agents_beside_shell();
    let (_dir, _) = s.open_new_note(agents, "note-links", "| k |\n|---|\n| https://a.example/cell |\n");
    s.frames(30);
    let at = on(&mut s, "https://a.example/cell");
    click(&mut s, at, Modifiers::NONE);
    assert!(opened().is_empty());
    // The table shows its source now: `| ` is before the address.
    let at = on(&mut s, "| https://a.example/cell |") + Vec2::new(40.0, 0.0);
    click(&mut s, at, Modifiers::COMMAND);
    assert_eq!(opened(), ["https://a.example/cell"]);
}
