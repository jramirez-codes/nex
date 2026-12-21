//! The editor's keys and edits, and a few frames through a real egui context.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};

use super::*;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };
const CTRL: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };

fn typed(e: &mut Editor, text: &str) {
    for c in text.chars() {
        e.insert_text(&c.to_string());
    }
}

#[test]
fn typing_and_changes() {
    let mut e = Editor::new("");
    typed(&mut e, "hello");
    assert_eq!(e.text(), "hello");
    assert!(e.take_changed());
    assert!(!e.take_changed());
    e.key(Key::ArrowLeft, NONE);
    assert!(!e.take_changed(), "a caret move is no change");
    assert_eq!(Editor::new("a\n").text(), "a\n", "a trailing newline stays");
}

#[test]
fn backspace_joins_lines_and_removes_markers() {
    let mut e = Editor::new("ab\ncd");
    e.set_caret(1, 0);
    assert!(e.key(Key::Backspace, NONE));
    assert_eq!((e.text().as_str(), e.caret()), ("abcd", (0, 2)));
    let mut e = Editor::new("- ");
    e.set_caret(0, 2);
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "", "the marker goes, not just its space");
    let mut e = Editor::new("- [ ] ");
    e.set_caret(0, 6);
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "");
    let mut e = Editor::new("ab\ncd");
    e.set_caret(0, 2);
    e.key(Key::Delete, NONE);
    assert_eq!(e.text(), "abcd");
}

#[test]
fn selecting_copying_and_cutting() {
    let mut e = Editor::new("hello");
    for _ in 0..3 {
        e.key(Key::ArrowRight, SHIFT);
    }
    assert_eq!(e.copy().as_deref(), Some("hel"));
    assert_eq!(e.cut().as_deref(), Some("hel"));
    assert_eq!(e.text(), "lo");
    assert_eq!(e.copy(), None);
    let mut e = Editor::new("one\ntwo");
    e.key(Key::A, CTRL);
    assert_eq!(e.copy().as_deref(), Some("one\ntwo"));
    typed(&mut e, "x");
    assert_eq!(e.text(), "x", "typing replaces everything");
}

#[test]
fn undo_and_redo_go_by_word() {
    let mut e = Editor::new("");
    typed(&mut e, "hello world");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "hello ");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "");
    e.key(Key::Y, CTRL);
    assert_eq!(e.text(), "hello ");
    e.key(Key::Z, Modifiers { shift: true, ..CTRL });
    assert_eq!(e.text(), "hello world");
    assert!(e.take_changed());
    e.set_text("fresh");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "fresh", "set_text starts the history over");
}

#[test]
fn pasting_lines() {
    let mut e = Editor::new("ab");
    e.set_caret(0, 1);
    e.paste("x\ny\r\nz");
    assert_eq!((e.text().as_str(), e.caret()), ("ax\ny\nzb", (2, 1)));
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), "ab", "one step");
}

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
fn enter_tab_and_lists() {
    let mut e = Editor::new("- a");
    e.set_caret(0, 3);
    e.key(Key::Enter, NONE);
    typed(&mut e, "b");
    assert_eq!(e.text(), "- a\n- b");
    e.key(Key::Tab, NONE);
    assert_eq!((e.text().as_str(), e.caret()), ("- a\n  - b", (1, 5)));
    e.key(Key::Tab, SHIFT);
    assert_eq!((e.text().as_str(), e.caret()), ("- a\n- b", (1, 3)));
    e.key(Key::Enter, NONE);
    e.key(Key::Enter, NONE);
    assert_eq!(e.text(), "- a\n- b\n", "Enter on an empty item ends the list");
    let mut e = Editor::new("plain");
    e.key(Key::Tab, NONE);
    assert_eq!(e.text(), "    plain");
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
fn the_title_is_selected_for_typing() {
    let mut e = Editor::new("# Untitled\n");
    e.caret_to_title();
    e.insert_text("Plan");
    assert_eq!(e.text(), "# Plan\n");
    assert!(e.take_changed());
    let mut e = Editor::new("Untitled");
    e.caret_to_title();
    e.insert_text("Plan");
    assert_eq!(e.text(), "Plan");
}

#[test]
fn set_text_clamps_the_caret_and_is_no_change() {
    let mut e = Editor::new("long line\nsecond");
    e.set_caret(1, 5);
    e.set_text("a");
    assert_eq!((e.caret(), e.text().as_str()), ((0, 1), "a"));
    assert!(!e.take_changed());
}

// ---- frames

struct Rig {
    ctx: egui::Context,
    time: f64,
    width: f32,
    focused: bool,
    edited: bool,
}

impl Rig {
    fn new() -> Rig {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        Rig { ctx, time: 0.0, width: 800.0, focused: true, edited: false }
    }

    /// One frame of `e`; the text it painted.
    fn frame(&mut self, e: &mut Editor, events: Vec<Event>) -> Vec<String> {
        self.time += 0.05;
        let theme = Theme::from_config(&crate::config::Config::default());
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 600.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let focused = self.focused;
        let mut changed = false;
        let out = self.ctx.run(input, |ctx| {
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                let args = EditorArgs { id: Id::new("editor"), theme: &theme, focused, animate: false };
                let out = e.show(ui, ui.painter(), rect, args);
                assert!(!out.blinks);
                changed |= out.changed;
            });
        });
        self.edited |= changed;
        let mut texts = Vec::new();
        for s in &out.shapes {
            collect(&s.shape, &mut texts);
        }
        texts
    }

    fn click(&mut self, e: &mut Editor, at: Pos2) {
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: NONE };
        for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            self.frame(e, events);
        }
    }
}

fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

const NOTE: &str = "# Title\n\nSome **bold** text\n- [ ] task";

#[test]
fn only_the_carets_block_is_raw() {
    let mut rig = Rig::new();
    let mut e = Editor::new(NOTE);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "# Title"), "the caret's heading is raw: {shown:?}");
    assert!(shown.iter().any(|t| t.contains("bold")));
    assert!(!shown.iter().any(|t| t.contains("**")), "the other lines render: {shown:?}");
    e.set_caret(2, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "Some **bold** text"), "{shown:?}");
    assert!(!shown.iter().any(|t| t.contains("# ")), "the heading renders again: {shown:?}");
    rig.focused = false;
    let shown = rig.frame(&mut e, vec![]);
    assert!(!shown.iter().any(|t| t.contains("**")), "nothing is raw without the keyboard: {shown:?}");
}

#[test]
fn a_code_block_is_raw_as_a_whole() {
    let mut rig = Rig::new();
    let mut e = Editor::new("```\nlet x = 1;\n```\nafter");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().filter(|t| t.as_str() == "```").count() == 2, "{shown:?}");
    e.set_caret(3, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(!shown.iter().any(|t| t.contains("```")), "{shown:?}");
    assert!(shown.iter().any(|t| t == "let x = 1;"));
}

#[test]
fn a_click_ticks_a_box_and_leaves_the_caret() {
    let mut rig = Rig::new();
    let mut e = Editor::new(NOTE);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (lay, scroll) = (&e.view.as_ref().expect("laid out").1, e.scroll.pos);
    let boxed = lay.lines[3].checkbox().expect("a rendered task has a box");
    let at = Pos2::new(boxed.center().x + lay.left, boxed.center().y - scroll);
    rig.click(&mut e, at);
    assert_eq!(e.text(), "# Title\n\nSome **bold** text\n- [x] task");
    assert!(rig.edited, "the frame reported it");
    assert_eq!(e.caret(), (0, 0));
    assert!(e.take_changed());
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "# Title"), "the same block is still raw: {shown:?}");
    e.key(Key::Z, CTRL);
    assert_eq!(e.text(), NOTE, "undone");
}

#[test]
fn a_click_places_the_caret_and_a_drag_selects() {
    let mut rig = Rig::new();
    let mut e = Editor::new("first line\nsecond line");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let lay = &e.view.as_ref().expect("laid out").1;
    let v = &lay.lines[1];
    let y = v.top + v.height / 2.0;
    let (from, to) = (Pos2::new(lay.left + 2.0, y), Pos2::new(lay.left + 400.0, y));
    let down = |pos| Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(from)]);
    rig.frame(&mut e, vec![down(from)]);
    assert_eq!(e.caret(), (1, 0));
    rig.frame(&mut e, vec![Event::PointerMoved(to)]);
    assert_eq!(e.caret(), (1, 11));
    assert_eq!(e.copy().as_deref(), Some("second line"));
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
