//! Moving the caret by key, and which keys the editor takes.

use egui::{Key, Modifiers, Vec2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;
use crate::project_notes::editor::tests::{CTRL, NONE, Rig, SHIFT, laid_out, layout_of};

#[test]
fn up_and_down_between_lines() {
    let mut e = Editor::new("ab\ncdef\ng");
    e.set_caret(1, 3);
    e.key(Key::ArrowUp, NONE);
    assert_eq!(e.caret(), (0, 2));
    e.key(Key::ArrowDown, NONE);
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret(), (2, 1));
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret(), (2, 1), "the end of the last line");
    e.key(Key::ArrowLeft, NONE);
    e.key(Key::ArrowLeft, NONE);
    assert_eq!(e.caret(), (1, 4), "left wraps to the line before");
    e.key(Key::Home, CTRL);
    assert_eq!(e.caret(), (0, 0));
    e.key(Key::End, CTRL);
    assert_eq!(e.caret(), (2, 1));
}

#[test]
fn keys_it_leaves_alone() {
    let mut e = Editor::new("a");
    assert!(!e.key(Key::Escape, NONE));
    assert!(!e.key(Key::C, CTRL));
    assert!(e.key(Key::ArrowLeft, NONE), "used even where it goes nowhere");
}

#[test]
fn words_move_and_delete() {
    let mut e = Editor::new("one two three");
    e.key(Key::End, NONE);
    e.key(Key::ArrowLeft, Modifiers { alt: true, ..NONE });
    assert_eq!(e.caret(), (0, 8));
    e.key(Key::Backspace, Modifiers { alt: true, ..NONE });
    assert_eq!(e.text(), "one three");
}

#[test]
fn up_and_down_follow_wrapped_rows() {
    let mut rig = Rig::new();
    rig.width = 300.0;
    let long = "word ".repeat(40);
    let mut e = Editor::new(&format!("{long}\nnext"));
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowDown, NONE);
    let (line, col) = e.caret();
    assert_eq!(line, 0, "down goes to the next row of the same line");
    assert!(col > 5, "col {col}");
    rig.frame(&mut e, vec![]);
    e.key(Key::End, NONE);
    let (line, end) = e.caret();
    assert_eq!(line, 0);
    assert!(end < long.chars().count(), "End stops at the row's end");
    e.key(Key::Home, NONE);
    assert!(e.caret().1 > 0 && e.caret().1 < end, "Home is the row's start");
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowUp, NONE);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.caret().0, 0);
}

#[test]
fn a_long_note_scrolls_to_the_caret() {
    let mut rig = Rig::new();
    let text = (0..80).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let mut e = Editor::new(&text);
    rig.frame(&mut e, vec![]);
    e.key(Key::End, CTRL);
    for _ in 0..30 {
        rig.frame(&mut e, vec![]);
    }
    assert!(e.scroll.pos > 100.0, "scrolled to {}", e.scroll.pos);
}

#[test]
fn the_editor_wants_only_its_own_combinations() {
    use crate::platform::{SHORTCUTS, ShortcutStyle};
    let m = |ctrl: bool, alt: bool, shift: bool| Modifiers { ctrl, alt, shift, command: ctrl, mac_cmd: false };
    for key in [Key::ArrowLeft, Key::ArrowUp, Key::Home, Key::PageDown, Key::Enter, Key::Backspace] {
        assert!(Editor::wants(key, Modifiers::NONE), "{key:?}");
        assert!(Editor::wants(key, Modifiers::SHIFT), "Shift+{key:?}");
    }
    // The app's: focus, swap and resize panes, switch tabs.
    assert!(!Editor::wants(Key::ArrowLeft, m(true, true, false)), "Ctrl+Alt+Left");
    assert!(!Editor::wants(Key::ArrowUp, m(false, true, true)), "Alt+Shift+Up");
    assert!(!Editor::wants(Key::ArrowRight, m(true, true, true)), "Ctrl+Shift+Alt+Right");
    assert!(!Editor::wants(Key::PageUp, m(true, false, false)), "Ctrl+PageUp");
    assert!(!Editor::wants(Key::ArrowDown, m(true, false, false)), "Ctrl+Down");
    assert!(!Editor::wants(Key::Tab, m(true, false, false)), "Ctrl+Tab");
    assert!(!Editor::wants(Key::A, m(true, false, true)), "Ctrl+Shift+A");
    assert!(!Editor::wants(Key::Enter, m(true, false, true)), "Ctrl+Shift+Enter: zoom the pane");
    assert!(!Editor::wants(Key::F, m(true, false, true)), "Ctrl+Shift+F");
    assert!(Editor::wants(Key::ArrowUp, m(false, true, false)), "Alt+Up: move the line");
    for key in [Key::F, Key::B, Key::I, Key::K, Key::Enter] {
        assert!(Editor::wants(key, super::CTRL), "Ctrl+{key:?}");
        assert!(key == Key::Enter || !Editor::wants(key, Modifiers::NONE), "{key:?} types");
    }
    if SHORTCUTS == ShortcutStyle::Ctrl {
        assert!(Editor::wants(Key::ArrowLeft, m(true, false, true)), "Ctrl+Shift+Left: a word");
        assert!(Editor::wants(Key::Home, m(true, false, false)), "Ctrl+Home");
        assert!(Editor::wants(Key::Z, m(true, false, true)), "Ctrl+Shift+Z");
        assert!(Editor::wants(Key::ArrowLeft, m(false, true, false)), "Alt+Left: a word");
        assert!(Editor::wants(Key::End, Modifiers::SHIFT), "Shift+End: select");
    }
}

#[test]
fn the_caret_walks_a_shown_marker() {
    for text in ["## Head", "- item", "  1. one", "- [ ] task", "> quote"] {
        let mut rig = Rig::new();
        let (e, _) = laid_out(&mut rig, text, 0);
        let lay = layout_of(&e);
        let v = &lay.lines[0];
        assert!(v.lead.is_some() && v.checkbox().is_none(), "{text}");
        let xs: Vec<f32> = (0..=v.marker).map(|c| lay.caret_rect(0, c).min.x).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "{text}: {xs:?}");
        assert!((xs[v.marker] - v.x).abs() < 1e-3, "{text}: the marker ends at the text");
        for (col, x) in xs.iter().enumerate() {
            let at = Vec2::new(x + 0.1, v.top + v.pitch / 2.0);
            assert_eq!(lay.col_at(0, at), col, "{text}");
        }
        let rects = lay.selection_rects(Pos::new(0, 0), Pos::new(0, v.marker));
        let width: f32 = rects.iter().map(|r| r.width()).sum();
        assert!((width - (v.x - xs[0])).abs() < 0.5, "{text}: {rects:?}");
    }
}

#[test]
fn a_page_up_or_down_never_goes_the_other_way() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "- one\n- two\n### Three **b**", 0);
    let end = (2, 15);
    for (from, key, to) in [((0, 0), Key::PageUp, (0, 0)), ((0, 1), Key::PageUp, (0, 0)), (end, Key::PageDown, end)] {
        for mods in [NONE, SHIFT] {
            e.set_caret(from.0, from.1);
            rig.frame(&mut e, vec![]);
            e.key(key, mods);
            assert_eq!(e.caret(), to, "{key:?} {mods:?} from {from:?}");
        }
    }
}
