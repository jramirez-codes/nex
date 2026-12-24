//! What the Move dialog shows, and what keeps its pick right: the highlight on its way, a list
//! that changes or scrolls under the pick, an error said whole, and when Move can be pressed.

use egui::text::Galley;
use egui::{Event, ImeEvent, Key, Modifiers, MouseWheelUnit, Rect, Shape, Vec2};
use nex_host::notes::Note;

use super::moving::{ask_move, drawn_at, files};
use super::moving_pick::{click_on, folder, forty, nothing_moved, press, type_in, with_folders};
use super::*;
use crate::app::workspace::panes::note_move::Pick;
use crate::ui::surfaces::paint::bold;

/// Turn the mouse wheel over the list by `points`: up for more than 0.
fn wheel(h: &mut TestApp, over: &str, points: f32) {
    let at = drawn_at(h, over);
    let turn = Event::MouseWheel { unit: MouseWheelUnit::Point, delta: Vec2::new(0.0, points), modifiers: Modifiers::NONE };
    h.frame(vec![Event::PointerMoved(at), turn]);
    h.frames(60);
}

/// The texts drawn that read `what`, and where.
fn drawn(h: &mut TestApp, what: &str) -> Vec<(std::sync::Arc<Galley>, Rect)> {
    fn add(shape: &Shape, what: &str, found: &mut Vec<(std::sync::Arc<Galley>, Rect)>) {
        match shape {
            Shape::Text(t) if t.galley.text() == what => found.push((t.galley.clone(), t.visual_bounding_rect())),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| add(s, what, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    h.frame(Vec::new()).shapes.iter().for_each(|s| add(&s.shape, what, &mut found));
    found
}

/// Whether Move is lit, as the button that can be pressed.
fn move_lit(h: &mut TestApp) -> bool {
    h.frames(2);
    let found = drawn(h, "Move");
    assert_eq!(found.len(), 1);
    found[0].0.job.sections[0].format.font_id.family == bold(14.0).family
}

/// The part of the highlight drawn in each of the next `n` frames.
fn frames_of_highlight(h: &mut TestApp, n: usize) -> Vec<Rect> {
    let mut seen = Vec::new();
    for _ in 0..n {
        seen.extend(h.app.note_move.highlight_seen());
        h.frames(1);
    }
    seen
}

#[test]
fn a_picked_folder_that_leaves_the_list_is_no_longer_picked() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    click_on(&mut h, "ideas");
    assert_eq!(h.app.note_move.picked(), folder("ideas"));

    std::fs::remove_dir_all(notes::notes_dir(dir.path()).join("ideas")).unwrap();
    let before = files(&dir);
    let left: Vec<Note> = notes::list(dir.path()).unwrap().into_iter().filter(|n| n.file == file).collect();
    h.app.project_notes.set(Folder::local(dir.path().to_path_buf()), left);
    // Enter in the very frame the list changes.
    press(&mut h, Key::Enter);
    assert_eq!(h.app.note_move.picked(), None);
    assert!(!move_lit(&mut h));
    nothing_moved(&mut h, &dir, &before);
}

#[test]
fn the_highlight_never_leaves_the_list_on_its_way_between_far_folders() {
    let (mut h, _dir) = forty();
    let title = drawn_at(&mut h, "Move “Plan”").y;
    let cancel = drawn(&mut h, "Cancel")[0].1.top();
    let inside = |seen: Vec<Rect>, what: &str| {
        assert!(seen.len() > 10, "{what}: {}", seen.len());
        for (i, r) in seen.iter().enumerate() {
            assert!(r.top() > title && r.bottom() < cancel, "{what}, frame {i}: {r:?} between {title} and {cancel}");
        }
    };
    // From the field to the last folder, far below what is seen.
    type_in(&mut h, "x");
    h.frames(30);
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    assert_eq!(h.app.note_move.picked(), folder("f39"));
    let seen = frames_of_highlight(&mut h, 40);
    inside(seen, "field to last");

    // From a folder scrolled away to one that is seen.
    wheel(&mut h, "f38", 5000.0);
    click_on(&mut h, "Notes (no folder)");
    h.frames(40);
    wheel(&mut h, "f02", -500.0);
    let row = drawn_at(&mut h, "f15");
    h.click(row);
    assert_eq!(h.app.note_move.picked(), folder("f15"));
    let seen = frames_of_highlight(&mut h, 40);
    inside(seen, "scrolled away to seen");
}

#[test]
fn an_arrow_at_the_end_brings_a_pick_scrolled_away_back_into_view() {
    let (mut h, _dir) = forty();
    press(&mut h, Key::ArrowUp);
    h.frames(60);
    wheel(&mut h, "f38", 5000.0);
    drawn_at(&mut h, "f00");
    let away = h.app.note_move.highlight().unwrap();
    press(&mut h, Key::ArrowDown);
    h.frames(60);
    assert_eq!(h.app.note_move.picked(), folder("f39"));
    let back = h.app.note_move.highlight().unwrap();
    assert!(back.top() < away.top() - 500.0, "{away:?} to {back:?}");
    assert_eq!(h.app.note_move.highlight_seen().unwrap().height(), back.height(), "all of it is seen");
}

#[test]
fn with_animations_off_the_list_jumps_to_the_pick() {
    let (mut h, _dir) = forty();
    crate::ui::motion::glide::set_animations(&h.ctx, false);
    key(&mut h, Key::ArrowUp, Modifiers::NONE);
    h.frames(2);
    let there = h.app.note_move.highlight();
    h.frames(30);
    assert_eq!(there, h.app.note_move.highlight());
}

#[test]
fn the_longest_error_is_said_whole_and_moves_no_button() {
    let long = "A folder's name can't contain \"..\", a backslash or a control character";
    for touch in [false, true] {
        let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
        h.app.chrome.soft_keyboard = touch;
        ask_move(&mut h, agents, dir.path(), &file);
        click_on(&mut h, "New folder");
        type_in(&mut h, "a\\b");
        let before = drawn(&mut h, "Cancel")[0].1;
        press(&mut h, Key::Enter);
        assert_eq!(h.app.note_move.error(), Some(long));
        h.frames(2);
        let (galley, at) = drawn(&mut h, long).remove(0);
        assert!(!galley.elided);
        assert_eq!(drawn(&mut h, "Cancel")[0].1, before);
        assert!(at.bottom() < before.top(), "clear of the buttons: {at:?}");
    }
}

#[test]
fn a_click_in_the_field_or_a_key_that_changes_nothing_keeps_the_error() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    type_in(&mut h, "../x");
    press(&mut h, Key::Enter);
    let error = h.app.note_move.error().map(str::to_string);
    assert!(error.is_some());
    click_on(&mut h, "../x");
    press(&mut h, Key::End);
    press(&mut h, Key::Delete);
    assert_eq!(h.app.note_move.error(), error.as_deref());
    assert!(!move_lit(&mut h));
}

#[test]
fn a_key_that_changes_no_text_leaves_the_folder_picked() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    type_in(&mut h, "plans");
    click_on(&mut h, "ideas");
    press(&mut h, Key::Delete);
    assert_eq!(h.app.note_move.picked(), folder("ideas"));
    // A click on the name picks it again.
    click_on(&mut h, "plans");
    assert_eq!(h.app.note_move.picked(), Some(Pick::Field));
}

#[test]
fn arrows_are_the_input_methods_while_it_composes() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    h.frame(vec![Event::Ime(ImeEvent::Enabled), Event::Ime(ImeEvent::Preedit("ni".into()))]);
    let picked = h.app.note_move.picked();
    for arrow in [Key::ArrowUp, Key::ArrowDown] {
        press(&mut h, arrow);
        assert_eq!(h.app.note_move.picked(), picked);
    }
    h.frame(vec![Event::Ime(ImeEvent::Commit("你".into()))]);
    h.frames(1);
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.app.note_move.picked(), folder("ideas"), "the word is done");
}

#[test]
fn move_is_lit_only_with_something_picked_and_no_error() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    assert!(!move_lit(&mut h), "nothing picked");
    click_on(&mut h, "ideas");
    assert!(move_lit(&mut h));
    type_in(&mut h, ".x");
    assert!(move_lit(&mut h), "not tried yet");
    press(&mut h, Key::Enter);
    assert!(!move_lit(&mut h), "an error is up");
    click_on(&mut h, "ideas");
    assert!(move_lit(&mut h));
}

#[test]
fn on_touch_a_tap_on_a_folder_lowers_the_keyboard() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    h.app.chrome.soft_keyboard = true;
    h.frames(2);
    ask_move(&mut h, agents, dir.path(), &file);
    assert!(!h.app.note_move.typing());
    click_on(&mut h, "New folder");
    assert!(h.app.note_move.typing());
    type_in(&mut h, "plans");
    click_on(&mut h, "ideas");
    assert!(!h.app.note_move.typing());
    assert_eq!(h.app.note_move.picked(), folder("ideas"));
}

#[test]
fn a_title_that_is_cut_is_shown_whole_on_hover() {
    let (mut h, dir, file, agents) = window();
    let title = "A note with a title far too long for the dialog that moves it anywhere";
    let request = crate::agents::Request::MoveNote {
        folder: Folder::local(dir.path().to_path_buf()),
        identity: identity(dir.path(), &file),
        file,
        title: title.into(),
    };
    ask(&mut h, agents, request);
    let at = drawn_at(&mut h, &format!("Move “{title}”"));
    assert!(drawn(&mut h, title).is_empty());
    h.frame(vec![Event::PointerMoved(at)]);
    h.frames(90);
    assert_eq!(drawn(&mut h, title).len(), 1);
}
