//! The Move dialog's pick and confirm: a tap or an arrow picks where the note would go,
//! under a highlight, and only Move or Enter moves it there.

use egui::{Event, Key, Modifiers, Pos2, Rect, Vec2};
use nex_host::notes::{self, Author};
use nex_host::util::now_ms;

use super::moving::{ask_move, drawn_at, files};
use super::*;
use crate::app::workspace::panes::note_move::Pick;

const TOP: &str = "Notes (no folder)";
const BAD_NAME: &str = "A folder's name can't start with a dot";

/// A window with the note "Plan" in `at` ("" is the top) and another note in each of
/// `folders`, listed; its file and the Agents pane.
pub(super) fn with_folders(folders: &[&str], at: &str) -> (TestApp, TempDir, String, u64) {
    let (h, dir, mut file, agents) = window();
    for folder in folders {
        let other = notes::create(dir.path(), "Other", "x\n", &Author::You, now_ms()).map(|n| n.file).unwrap();
        notes::move_if(dir.path(), &other, &identity(dir.path(), &other), folder).unwrap();
    }
    if !at.is_empty() {
        notes::move_if(dir.path(), &file, &identity(dir.path(), &file), at).unwrap();
        file = format!("{at}/{file}");
    }
    let mut h = h;
    // A process poll drops the notes of a folder with no agent in it, as this one.
    h.app.timers.last_proc_poll = std::time::Instant::now() + std::time::Duration::from_secs(3600);
    h.app.project_notes.set(Folder::local(dir.path().to_path_buf()), notes::list(dir.path()).unwrap());
    (h, dir, file, agents)
}

pub(super) fn folder(name: &str) -> Option<Pick> {
    Some(Pick::Folder(name.into()))
}

/// Click the text reading `what`.
pub(super) fn click_on(h: &mut TestApp, what: &str) {
    let at = drawn_at(h, what);
    h.click(at);
    h.frames(2);
}

pub(super) fn type_in(h: &mut TestApp, text: &str) {
    h.frame(vec![Event::Text(text.into())]);
    h.frames(1);
}

pub(super) fn press(h: &mut TestApp, pressed: Key) {
    key(h, pressed, Modifiers::NONE);
    h.frames(1);
}

/// The dialog is still up and the folder's notes are still `before`.
pub(super) fn nothing_moved(h: &mut TestApp, dir: &TempDir, before: &[String]) {
    settle_jobs(h);
    assert!(h.app.note_move.asking(), "the dialog stays");
    assert!(!h.app.note_move.busy());
    assert_eq!(files(dir), before);
}

/// Until the move is done and the note is at `to`.
fn moved_to(h: &mut TestApp, dir: &TempDir, to: &str) {
    until(h, "the move", |h| !h.app.note_move.asking() && !h.app.note_move.busy());
    assert!(files(dir).iter().any(|f| f == to), "{to}: {:?}", files(dir));
}

#[test]
fn a_click_picks_another_changes_the_pick_and_cancel_moves_nothing() {
    let (mut h, dir, file, agents) = with_folders(&["ideas", "plans"], "");
    let before = files(&dir);
    ask_move(&mut h, agents, dir.path(), &file);
    assert_eq!(h.app.note_move.picked(), None);

    for name in ["ideas", "plans"] {
        click_on(&mut h, name);
        assert_eq!(h.app.note_move.picked(), folder(name));
        nothing_moved(&mut h, &dir, &before);
    }
    click_on(&mut h, "Cancel");
    assert!(!h.app.note_move.asking(), "the dialog is gone");
    settle_jobs(&mut h);
    assert!(!h.app.note_move.busy());
    assert_eq!(files(&dir), before);
}

#[test]
fn the_folder_the_note_is_in_cant_be_picked_and_move_with_nothing_picked_does_nothing() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    let before = files(&dir);
    ask_move(&mut h, agents, dir.path(), &file);
    click_on(&mut h, TOP);
    assert_eq!(h.app.note_move.picked(), None);
    assert_eq!(h.app.note_move.highlight(), None);

    click_on(&mut h, "Move");
    nothing_moved(&mut h, &dir, &before);
    press(&mut h, Key::Enter);
    nothing_moved(&mut h, &dir, &before);
    assert_eq!(h.app.note_move.error(), None);
}

#[test]
fn arrows_skip_the_current_folder_stop_at_the_ends_and_reach_a_typed_name() {
    let (mut h, dir, file, agents) = with_folders(&["a", "b", "c"], "b");
    ask_move(&mut h, agents, dir.path(), &file);
    for want in ["", "a", "c", "c"] {
        press(&mut h, Key::ArrowDown);
        assert_eq!(h.app.note_move.picked(), folder(want), "down");
    }
    for want in ["a", "", ""] {
        press(&mut h, Key::ArrowUp);
        assert_eq!(h.app.note_move.picked(), folder(want), "up");
    }

    type_in(&mut h, "z");
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.app.note_move.picked(), folder("c"));
    for _ in 0..2 {
        press(&mut h, Key::ArrowDown);
        assert_eq!(h.app.note_move.picked(), Some(Pick::Field));
    }
    press(&mut h, Key::Enter);
    moved_to(&mut h, &dir, &file.replacen("b/", "z/", 1));
}

#[test]
fn with_nothing_picked_up_starts_at_the_last_folder_and_enter_moves_there() {
    let (mut h, dir, file, agents) = with_folders(&["a", "c"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.app.note_move.picked(), folder("c"));
    press(&mut h, Key::Enter);
    moved_to(&mut h, &dir, &format!("c/{file}"));
}

#[test]
fn typing_picks_the_name_and_clearing_it_unpicks() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    type_in(&mut h, "ab");
    assert_eq!(h.app.note_move.picked(), Some(Pick::Field));
    press(&mut h, Key::Backspace);
    assert_eq!(h.app.note_move.picked(), Some(Pick::Field), "a letter is left");
    press(&mut h, Key::Backspace);
    assert_eq!(h.app.note_move.picked(), None);
}

#[test]
fn a_folder_picked_after_typing_is_moved_to_and_not_the_name() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    type_in(&mut h, "plans");
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.app.note_move.picked(), folder("ideas"));
    drawn_at(&mut h, "plans");
    press(&mut h, Key::Enter);
    moved_to(&mut h, &dir, &format!("ideas/{file}"));
}

#[test]
fn an_invalid_name_is_said_and_move_waits_for_it_to_change() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    let before = files(&dir);
    ask_move(&mut h, agents, dir.path(), &file);
    type_in(&mut h, "../x");
    press(&mut h, Key::Enter);
    assert_eq!(h.app.note_move.error(), Some(BAD_NAME));
    drawn_at(&mut h, BAD_NAME);
    click_on(&mut h, "Move");
    nothing_moved(&mut h, &dir, &before);
    assert_eq!(h.app.note_move.error(), Some(BAD_NAME));

    type_in(&mut h, "y");
    assert_eq!(h.app.note_move.error(), None, "typing on");

    press(&mut h, Key::Enter);
    assert_eq!(h.app.note_move.error(), Some(BAD_NAME));
    click_on(&mut h, "ideas");
    assert_eq!(h.app.note_move.error(), None, "a folder picked");
    drawn_at(&mut h, "../xy");
    click_on(&mut h, "Move");
    moved_to(&mut h, &dir, &format!("ideas/{file}"));
}

/// Where the highlight is going; it is there.
fn highlight(h: &TestApp) -> Rect {
    h.app.note_move.highlight().expect("a highlight")
}

#[test]
fn the_highlight_goes_to_the_row_picked_and_to_the_typed_name() {
    let (mut h, dir, file, agents) = with_folders(&["ideas", "plans"], "");
    ask_move(&mut h, agents, dir.path(), &file);
    assert_eq!(h.app.note_move.highlight(), None);
    let rows: Vec<Pos2> = [TOP, "ideas", "plans"].into_iter().map(|row| drawn_at(&mut h, row)).collect();

    click_on(&mut h, "ideas");
    let on = highlight(&h);
    assert!(on.contains(drawn_at(&mut h, "ideas")), "{on:?}");
    assert!(!on.contains(drawn_at(&mut h, "plans")), "{on:?}");

    type_in(&mut h, "zed");
    let typed = drawn_at(&mut h, "zed");
    let on = highlight(&h);
    assert!(on.contains(typed), "{on:?} {typed:?}");
    assert!(rows.iter().all(|row| row.y < typed.y && !on.contains(*row)), "{on:?} {rows:?}");
}

#[test]
fn on_touch_a_tap_picks_and_move_moves_with_nothing_typed() {
    let (mut h, dir, file, agents) = with_folders(&["ideas"], "");
    let before = files(&dir);
    h.app.chrome.soft_keyboard = true;
    h.frames(2);
    ask_move(&mut h, agents, dir.path(), &file);
    click_on(&mut h, "ideas");
    assert_eq!(h.app.note_move.picked(), folder("ideas"));
    nothing_moved(&mut h, &dir, &before);
    click_on(&mut h, "Move");
    moved_to(&mut h, &dir, &format!("ideas/{file}"));
}

/// The dialog up over a list of 40 folders, `f00` to `f39`.
pub(super) fn forty() -> (TestApp, TempDir) {
    let names: Vec<String> = (0..40).map(|n| format!("f{n:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut h, dir, file, agents) = with_folders(&names, "");
    ask_move(&mut h, agents, dir.path(), &file);
    (h, dir)
}

#[test]
fn a_folder_stepped_to_below_the_window_is_scrolled_into_view() {
    let (mut h, _dir) = forty();
    for _ in 0..40 {
        press(&mut h, Key::ArrowDown);
    }
    assert_eq!(h.app.note_move.picked(), folder("f39"));
    h.frames(60);
    let row = drawn_at(&mut h, "f39");
    let on = highlight(&h);
    assert!(on.contains(row), "{on:?} {row:?}");
    let window = Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 800.0));
    assert!(window.contains_rect(on), "{on:?}");
}
