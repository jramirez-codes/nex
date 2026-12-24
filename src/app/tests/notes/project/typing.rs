//! Keys and text in an open note: the editor's selection keys come before the app's, other app
//! shortcuts still run, an IME commit types, and quitting writes what was typed.

use nex_host::notes;

use crate::app::tests::notes::project::{key, window};
use crate::app::tests::{TempDir, TestApp};
use crate::session::PaneKind;

/// A window with a note pane focused and `text` typed into it.
fn typed_note(text: &str) -> (TestApp, TempDir, u64) {
    let (mut h, dir, file, agents) = window();
    let id = h.open_note(agents, dir.path(), file);
    assert_eq!(h.app.focused_pane(), Some(id));
    // Typing before the note is read would be overwritten by it.
    h.wait_for_note_text(id);
    h.app.panes.note_mut(id).unwrap().insert_text(text);
    (h, dir, id)
}

#[test]
fn the_editor_takes_its_selection_keys_before_the_app_does() {
    use egui::{Key, Modifiers};
    let (mut h, _dir, id) = typed_note("hello world");
    let selected = |h: &TestApp| h.app.panes.note(id).unwrap().copy();
    key(&mut h, Key::Home, Modifiers::NONE);
    key(&mut h, Key::End, Modifiers::SHIFT);
    assert!(selected(&h).is_some_and(|t| t.starts_with("hello world")), "Shift+End");

    key(&mut h, Key::End, Modifiers::NONE);
    // The word key: Ctrl on Linux and Windows, Option on macOS.
    let word_key = match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => Modifiers::CTRL,
        crate::platform::ShortcutStyle::Cmd => Modifiers::ALT,
    };
    key(&mut h, Key::ArrowLeft, word_key | Modifiers::SHIFT);
    let word = selected(&h).expect("Ctrl+Shift+Left (Option+Shift+Left on macOS) selects");
    assert!(!word.is_empty(), "{word:?}");
}

#[test]
fn an_app_shortcut_the_editor_doesnt_use_still_runs() {
    use egui::{Key, Modifiers};
    let (mut h, _dir, id) = typed_note("hello");
    let before = h.app.panes.ids(PaneKind::Agents).count();
    // The Agents toggle: Ctrl+Shift+A, Cmd+Shift+A on macOS.
    let app_key = match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => Modifiers::CTRL,
        crate::platform::ShortcutStyle::Cmd => Modifiers::MAC_CMD | Modifiers::COMMAND,
    };
    key(&mut h, Key::A, app_key | Modifiers::SHIFT);
    h.frames(2);
    assert_ne!(h.app.panes.ids(PaneKind::Agents).count(), before, "Ctrl+Shift+A toggled the Agents pane");
    assert!(h.app.panes.note(id).unwrap().text().contains("hello"));
}

#[test]
fn quitting_closes_the_note_panes_and_their_text_is_written() {
    let (mut h, dir, id) = typed_note("on quit ");
    let file = h.app.panes.note(id).unwrap().file().to_string();
    h.app.finish_notes_on_exit(std::time::Duration::from_secs(10));
    assert!(!h.app.panes.has(PaneKind::Note));
    let text = notes::read(dir.path(), &file).expect("the note");
    assert!(text.contains("on quit "), "{text:?}");
}

#[test]
fn an_ime_commit_types_into_the_note() {
    let (mut h, _dir, id) = typed_note("");
    h.frame(vec![egui::Event::Ime(egui::ImeEvent::Commit("hi".into()))]);
    assert!(h.app.panes.note(id).unwrap().text().contains("hi"));
}
