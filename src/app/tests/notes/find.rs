//! Find in a note in the whole app: its keys, Back, and the terminal's own search beside it.

use egui::{Event, Id, Key, Modifiers, PointerButton, Pos2, Vec2};

use crate::app::actions::Action;
use crate::app::input::keymap;
use crate::app::tests::{TempDir, TestApp, quiet_shell};
use crate::pane::PaneId;
use crate::platform::{SHORTCUTS, ShortcutStyle};
use crate::ui::overlays::edit_menu::{MenuItem, MenuStyle};

const NOTE: &str = "First line here.\nThe needle is here.\nLast line.\n";

/// A window with a focused note pane holding [`NOTE`], the note's folder, and the shell's pane.
fn note_window() -> (TestApp, TempDir, PaneId, PaneId) {
    window_of(Vec2::new(1400.0, 800.0), NOTE)
}

/// The same in a window of size `screen`, holding `note`.
fn window_of(screen: Vec2, note: &str) -> (TestApp, TempDir, PaneId, PaneId) {
    let mut s = TestApp::new(quiet_shell(), screen);
    s.app.bindings = keymap::bindings_for(SHORTCUTS);
    s.frames(2);
    let shell = s.app.focused_pane().unwrap();
    let agents = s.split_agents_beside_shell();
    let (dir, id) = s.open_new_note(agents, "find-notes", note);
    s.frames(30);
    assert_eq!(s.app.focused_pane(), Some(id));
    (s, dir, id, shell)
}

/// Press and release `k` with `modifiers`, a frame each.
fn press(s: &mut TestApp, k: Key, modifiers: Modifiers) {
    for pressed in [true, false] {
        let mut input = s.input(vec![Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers }]);
        input.modifiers = modifiers;
        s.frame_with(input);
    }
}

fn type_text(s: &mut TestApp, text: &str) {
    let input = s.input(vec![Event::Text(text.to_string())]);
    s.frame_with(input);
}

fn text(s: &TestApp, id: PaneId) -> String {
    s.app.panes.note(id).unwrap().text()
}

fn finding(s: &TestApp, id: PaneId) -> bool {
    s.app.panes.note(id).unwrap().finding()
}

/// The editor's command key: Ctrl, Cmd on macOS.
const CTRL: Modifiers = match SHORTCUTS {
    ShortcutStyle::Ctrl => Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    ShortcutStyle::Cmd => Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE },
};

#[test]
fn ctrl_f_finds_in_the_note_and_escape_leaves_the_match_to_type_over() {
    let (mut s, _dir, id, _) = note_window();
    // The folder's note has a title above [`NOTE`].
    let before = text(&s, id);
    press(&mut s, Key::F, CTRL);
    assert!(finding(&s, id));
    type_text(&mut s, "needle");
    press(&mut s, Key::Enter, Modifiers::NONE);
    assert_eq!(text(&s, id), before);
    press(&mut s, Key::Escape, Modifiers::NONE);
    assert!(!finding(&s, id));
    type_text(&mut s, "pin");
    assert_eq!(text(&s, id), before.replace("needle", "pin"));
}

#[test]
fn escape_with_the_field_open_stays_on_the_tab() {
    let (mut s, _dir, id, _) = note_window();
    let ctx = s.ctx.clone();
    assert!(!s.app.escape_closes(&ctx));
    press(&mut s, Key::F, CTRL);
    assert!(s.app.escape_closes(&ctx), "Back closes the field first");
    press(&mut s, Key::Escape, Modifiers::NONE);
    assert!(!finding(&s, id));
    assert!(!s.app.escape_closes(&ctx));
}

#[test]
fn the_terminals_search_still_works() {
    let (mut s, _dir, id, shell) = note_window();
    s.app.focus_pane(shell);
    s.frames(2);
    s.act(Action::ToggleSearch);
    s.frames(2);
    assert!(s.app.input.search.is_some());
    assert!(!finding(&s, id));
    press(&mut s, Key::Escape, Modifiers::NONE);
    assert!(s.app.input.search.is_none());
}

fn click(s: &mut TestApp, pos: Pos2) {
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for event in [Event::PointerMoved(pos), button(true), button(false)] {
        let input = s.input(vec![event]);
        s.frame_with(input);
    }
    s.frames(30);
}

#[test]
fn a_press_on_the_field_is_not_the_notes_and_no_match_hides_under_it() {
    let note = "- [ ] a box\n- item\n  - under it\nThe needle is here.\n";
    let (mut s, _dir, id, _) = window_of(Vec2::new(700.0, 500.0), note);
    let before = text(&s, id);
    press(&mut s, Key::F, CTRL);
    // The title, on the note's first line.
    type_text(&mut s, "Plan");
    s.frames(30);
    let strip = s.ctx.read_response(Id::new(("note-find", id))).expect("the field's strip").rect;
    let editor = s.ctx.read_response(Id::new(("note-editor", id))).expect("the editor").rect;
    assert!(editor.top() >= strip.bottom(), "{editor:?} {strip:?}");
    let found = s.app.panes.note(id).unwrap().selection_rect().expect("the match is shown");
    assert!(found.top() >= strip.bottom(), "{found:?} {strip:?}");
    let mut x = strip.left() + 4.0;
    while x < strip.right() {
        for y in [strip.top() + 8.0, strip.center().y, strip.bottom() - 1.0] {
            click(&mut s, Pos2::new(x, y));
        }
        x += 24.0;
    }
    assert!(finding(&s, id));
    assert_eq!(text(&s, id), before, "no box ticked");
    assert_eq!(s.app.panes.note(id).unwrap().copy().as_deref(), Some("Plan"));
    assert_eq!(s.app.panes.note(id).unwrap().selection_rect(), Some(found), "nothing folded or moved");
}

#[test]
fn the_edit_menu_offers_no_cut_while_the_field_is_open() {
    let (mut s, _dir, id, _) = note_window();
    press(&mut s, Key::F, CTRL);
    type_text(&mut s, "needle");
    s.app.open_edit_menu(id, MenuStyle::Mouse);
    s.frames(2);
    let items = s.app.edit_menu_items().expect("the menu shows");
    assert!(items.contains(&MenuItem::Copy) && !items.contains(&MenuItem::Cut), "{items:?}");
}

#[test]
fn a_held_ctrl_f_opens_the_field_once() {
    let (mut s, _dir, id, _) = note_window();
    // Pressed again with no release between: egui calls the later ones repeats.
    for _ in 0..4 {
        let mut input = s.input(vec![Event::Key { key: Key::F, physical_key: None, pressed: true, repeat: true, modifiers: CTRL }]);
        input.modifiers = CTRL;
        s.frame_with(input);
        assert!(finding(&s, id));
    }
}
