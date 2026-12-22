//! Keys in the listing: moving the selection and type-to-find.

use super::*;

#[test]
fn arrow_keys_navigate_but_letters_type_to_find() {
    let (dir, mut h) = long_folder("ui-keys");
    h.b.view = crate::config::View::Grid;
    h.frame(vec![]);
    let cols = h.b.cols;
    assert!(cols > 1);
    h.b.selected = 0;
    assert!(h.b.key(egui::Key::ArrowDown, Modifiers::NONE));
    assert_eq!(h.b.selected, cols);
    assert!(!h.b.key(egui::Key::J, Modifiers::NONE), "letters are text here");
    assert!(!h.b.key(egui::Key::ArrowDown, Modifiers::CTRL));
    assert_eq!(h.b.selected, cols);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Home / End / Page Up / Page Down still move with Ctrl or Cmd held (Ctrl+End goes to the last
/// item, as in other file managers); the arrows with Ctrl are left to shortcuts.
#[test]
fn ctrl_home_and_end_still_move() {
    let (dir, mut h) = long_folder("ui-ctrl-keys");
    h.b.selected = 3;
    assert!(h.b.key(egui::Key::End, Modifiers::COMMAND));
    assert_eq!(h.b.selected, h.b.entries.len() - 1);
    assert!(h.b.key(egui::Key::Home, Modifiers::CTRL));
    assert_eq!(h.b.selected, 0);
    assert!(h.b.key(egui::Key::PageDown, Modifiers::COMMAND));
    assert!(h.b.selected > 0);
    assert!(!h.b.key(egui::Key::ArrowDown, Modifiers::CTRL));
    std::fs::remove_dir_all(dir).unwrap();
}

/// A key moving the selection during a fling brings it into view, and the fling doesn't carry
/// it off again.
#[test]
fn a_key_during_a_fling_keeps_the_selection_in_view() {
    let (dir, mut h) = long_folder("ui-fling-key");
    fling(&mut h);
    assert!(h.b.key(egui::Key::Home, Modifiers::NONE));
    settle(&mut h);
    assert_eq!((h.b.selected, h.b.scroll.pos), (0, 0.0), "the fling carried the selection off screen");
    std::fs::remove_dir_all(dir).unwrap();
}
