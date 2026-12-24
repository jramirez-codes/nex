//! Find in a note in the whole app: its keys, Back, and the terminal's own search beside it.

use egui::{Event, Key, Modifiers, Vec2};

use crate::app::actions::Action;
use crate::app::input::keymap;
use crate::app::tests::{TempDir, TestApp, quiet_shell};
use crate::pane::PaneId;
use crate::platform::ShortcutStyle;

const NOTE: &str = "First line here.\nThe needle is here.\nLast line.\n";

/// A window with a focused note pane holding [`NOTE`], the note's folder, and the shell's pane.
fn note_window() -> (TestApp, TempDir, PaneId, PaneId) {
    let mut s = TestApp::new(quiet_shell(), Vec2::new(1400.0, 800.0));
    s.app.bindings = keymap::bindings_for(ShortcutStyle::Ctrl);
    s.frames(2);
    let shell = s.app.focused_pane().unwrap();
    let agents = s.split_agents_beside_shell();
    let (dir, id) = s.open_new_note(agents, "find-notes", NOTE);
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

const CTRL: Modifiers = Modifiers { alt: false, ctrl: true, shift: false, mac_cmd: false, command: true };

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
