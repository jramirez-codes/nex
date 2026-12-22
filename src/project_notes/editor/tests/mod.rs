//! The editor's keys and edits, and a few frames through a real egui context.

mod folding;
mod rules;
mod zoom;

use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect, TouchDeviceId, TouchId, TouchPhase, Vec2};

use super::*;
use crate::project_notes::editor::view::{Hit, Layout};

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers { shift: true, ..Modifiers::NONE };
/// The editor's command key (undo, select all, Home/End of the note): Ctrl, Cmd on macOS.
pub(super) const CTRL: Modifiers = match crate::platform::SHORTCUTS {
    crate::platform::ShortcutStyle::Ctrl => Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
    crate::platform::ShortcutStyle::Cmd => Modifiers { mac_cmd: true, command: true, ..Modifiers::NONE },
};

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

pub(super) struct Rig {
    ctx: egui::Context,
    time: f64,
    pub(super) width: f32,
    pub(super) focused: bool,
    edited: bool,
    /// The zoom the editor is shown at.
    pub(super) zoom: f32,
    /// The pane is used by finger.
    pub(super) touch: bool,
    pub(super) theme: Theme,
    /// Something drawn over the editor (a menu, a dialog) that takes the pointer there.
    pub(super) cover: Option<Rect>,
    /// How often the edit menu was asked for.
    pub(super) menus: usize,
    /// The text the last frame painted, and where.
    pub(super) painted: Vec<(Pos2, std::sync::Arc<egui::Galley>)>,
    /// The rects the last frame painted.
    pub(super) rects: Vec<egui::Rect>,
    /// The last frame's recoloured text: the colour, and what it is clipped to.
    tinted: Vec<(egui::Color32, Rect)>,
    /// Everything put on the clipboard so far.
    pub(super) copied: Vec<String>,
}

impl Rig {
    pub(super) fn new() -> Rig {
        let ctx = egui::Context::default();
        crate::render::fonts::install(&ctx, &crate::config::Config::default());
        Rig {
            ctx,
            time: 0.0,
            width: 800.0,
            focused: true,
            edited: false,
            zoom: 1.0,
            touch: false,
            theme: Theme::from_config(&crate::config::Config::default()),
            cover: None,
            menus: 0,
            painted: Vec::new(),
            rects: Vec::new(),
            tinted: Vec::new(),
            copied: Vec::new(),
        }
    }

    /// One frame of `e`; the text it painted.
    pub(super) fn frame(&mut self, e: &mut Editor, events: Vec<Event>) -> Vec<String> {
        self.time += 0.05;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(self.width, 600.0))),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let (focused, zoom, touch) = (self.focused, self.zoom, self.touch);
        let (mut changed, mut menus) = (false, 0);
        let (theme, cover) = (&self.theme, self.cover);
        let out = self.ctx.run(input, |ctx| {
            if let Some(r) = cover {
                egui::Area::new(Id::new("cover")).order(egui::Order::Foreground).fixed_pos(r.min).show(ctx, |ui| {
                    ui.allocate_exact_size(r.size(), egui::Sense::click());
                });
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                let rect = ui.max_rect();
                let args = EditorArgs { id: Id::new("editor"), theme, focused, animate: false, zoom, touch };
                let out = e.show(ui, ui.painter(), rect, args);
                assert!(!out.blinks);
                changed |= out.changed;
                menus += usize::from(out.menu.is_some());
            });
        });
        self.edited |= changed;
        self.menus += menus;
        let mut texts = Vec::new();
        self.rects.clear();
        self.painted = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.pos, t.galley.clone())),
                _ => None,
            })
            .collect();
        self.tinted = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => t.override_text_color.map(|c| (c, s.clip_rect)),
                _ => None,
            })
            .collect();
        for s in &out.shapes {
            collect(&s.shape, &mut texts);
            collect_rects(&s.shape, &mut self.rects);
        }
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = c {
                self.copied.push(text.clone());
            }
        }
        texts
    }

    /// A finger at `pos` in `phase`, as egui-winit sends it: a touch with the pointer.
    pub(super) fn touch(&mut self, e: &mut Editor, phase: TouchPhase, pos: Pos2) {
        let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
        let mut ev = vec![Event::Touch { device_id: TouchDeviceId(1), id: TouchId(0), phase, pos, force: None }];
        match phase {
            TouchPhase::Start => ev.extend([Event::PointerMoved(pos), button(true)]),
            TouchPhase::Move => ev.push(Event::PointerMoved(pos)),
            _ => ev.extend([button(false), Event::PointerGone]),
        }
        self.frame(e, ev);
    }

    pub(super) fn click(&mut self, e: &mut Editor, at: Pos2) {
        let press = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: NONE };
        for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
            self.frame(e, events);
        }
    }
}

fn collect_rects(shape: &egui::Shape, out: &mut Vec<egui::Rect>) {
    match shape {
        egui::Shape::Rect(r) => out.push(r.rect),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_rects(s, out)),
        _ => {}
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
    assert!(shown.iter().any(|t| t == "# ") && shown.iter().any(|t| t == "Title"), "the caret's heading shows its marker: {shown:?}");
    assert!(shown.iter().any(|t| t.contains("bold")));
    assert!(!shown.iter().any(|t| t.contains("**")), "the other lines render: {shown:?}");
    e.set_caret(2, 7);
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
    assert!(shown.iter().any(|t| t == "# "), "the same marker still shows: {shown:?}");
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

// ---- code blocks that aren't raw

const CODE_NOTE: &str = "```\nlet x = 1;\n```\nafter the block, a longer line";

fn rendered_code(rig: &mut Rig) -> Editor {
    let mut e = Editor::new(CODE_NOTE);
    e.set_caret(3, 0);
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    e
}

fn layout_of(e: &Editor) -> &Layout {
    &e.view.as_ref().expect("laid out").1
}

/// Frames of `e` until its code colours are in and laid out.
fn colored(rig: &mut Rig, e: &mut Editor) {
    rig.frame(e, vec![]);
    while e.highlights.busy() {
        std::thread::yield_now();
        rig.frame(e, vec![]);
    }
}

/// The colours the text of line `line` is drawn in.
fn drawn(e: &Editor, line: usize) -> Vec<egui::Color32> {
    layout_of(e).lines[line].galley.as_ref().expect("drawn").job.sections.iter().map(|s| s.format.color).collect()
}

#[test]
fn a_code_blocks_layout_does_not_wait_for_its_colours() {
    let mut rig = Rig::new();
    let mut e = Editor::new("```ts\nconst a: number = 1;\n```");
    let gate = e.highlights.gate.clone();
    let held = gate.lock().unwrap();
    rig.frame(&mut e, vec![]);
    assert_eq!(drawn(&e, 1).len(), 1, "plain until the colours are ready");
    drop(held);
    colored(&mut rig, &mut e);
    assert!(drawn(&e, 1).len() > 1, "then laid out again: {:?}", drawn(&e, 1));
}

/// The colour each char of line `line` is drawn in.
fn drawn_chars(e: &Editor, line: usize) -> Vec<egui::Color32> {
    let job = &layout_of(e).lines[line].galley.as_ref().expect("drawn").job;
    job.sections.iter().flat_map(|s| job.text[s.byte_range.clone()].chars().map(|_| s.format.color)).collect()
}

#[test]
fn a_keystrokes_own_frame_keeps_the_lines_colours() {
    let line = "let é = \"a😀b\"; // c";
    // A block of one line and one of more, typed in before, inside and after multi-byte chars.
    for text in [format!("```rust\n{line}\n```"), format!("```rust\n{line}\nlet z = 1;\n```")] {
        for (col, typed) in [(4, "x"), (5, "x"), (10, "é"), (11, "😀"), (line.chars().count(), "d")] {
            let mut rig = Rig::new();
            let mut e = Editor::new(&text);
            e.set_caret(1, col);
            colored(&mut rig, &mut e);
            let mut want = drawn_chars(&e, 1);
            assert!(want.windows(2).any(|w| w[0] != w[1]), "coloured");

            let gate = e.highlights.gate.clone();
            let _held = gate.lock().unwrap();
            e.insert_text(typed);
            rig.frame(&mut e, vec![]);
            let got = drawn_chars(&e, 1);
            // The typed char's own colour is the worker's to say.
            want.insert(col, got[col]);
            assert_eq!(got, want, "{typed} at {col} in {text:?}");
        }
    }
}

#[test]
fn a_keystroke_in_a_long_code_block_highlights_a_bounded_number_of_lines() {
    use std::sync::atomic::Ordering;
    let mut rig = Rig::new();
    let mut e = Editor::new(&format!("```rust\n{}```", "let a = 1;\n".repeat(3000)));
    e.set_caret(1500, 0);
    colored(&mut rig, &mut e);
    let read = e.highlights.highlighted.clone();
    assert_eq!(read.load(Ordering::Relaxed), 3000);

    e.insert_text("x");
    colored(&mut rig, &mut e);
    assert_eq!(read.load(Ordering::Relaxed), 3001, "only the edited line");

    // An opening comment recolours all that follows.
    e.insert_text("/*");
    colored(&mut rig, &mut e);
    assert_eq!(drawn(&e, 3000).len(), 1, "the last line is all comment: {:?}", drawn(&e, 3000));
}

#[test]
fn a_click_in_a_rendered_code_line_lands_on_the_char() {
    let mut rig = Rig::new();
    let e = rendered_code(&mut rig);
    let lay = layout_of(&e);
    assert!(lay.lines[0].galley.is_none() && !lay.lines[1].raw, "the block is rendered");
    let (x, y) = (lay.caret_rect(1, 3).min.x + 0.5, lay.lines[1].top + 2.0);
    assert_eq!(lay.col_at(1, Vec2::new(x, y)), 3);
    assert_eq!(lay.hit(Vec2::new(x, y)), Some(Hit::Text(Pos::new(1, 3))));
    let past = lay.hit(Vec2::new(600.0, y));
    assert_eq!(past, Some(Hit::Text(Pos::new(1, 10))), "past the end is the end");
    let on_fence = lay.hit(Vec2::new(x, lay.lines[0].top + 2.0));
    assert_eq!(on_fence, Some(Hit::Text(Pos::new(0, 0))), "a blank fence row is its own line");
}

#[test]
fn up_and_down_keep_their_x_through_a_code_block() {
    let mut rig = Rig::new();
    let mut e = rendered_code(&mut rig);
    e.set_caret(3, 6);
    rig.frame(&mut e, vec![]);
    let x = layout_of(&e).caret_rect(3, 6).min.x;
    e.key(Key::ArrowUp, NONE);
    assert_eq!(e.caret().0, 2, "onto the closing fence");
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowUp, NONE);
    let (line, col) = e.caret();
    assert_eq!(line, 1);
    let at = layout_of(&e).caret_rect(1, col).min.x;
    assert!((at - x).abs() < 8.0, "x {x} became {at}");
    assert!(col > 0);
    rig.focused = false;
    rig.frame(&mut e, vec![]);
    rig.focused = true;
    e.key(Key::ArrowDown, NONE);
    assert_eq!(e.caret().0, 2);
    rig.frame(&mut e, vec![]);
    e.key(Key::ArrowDown, NONE);
    let (line, col) = e.caret();
    assert_eq!(line, 3);
    let back = layout_of(&e).caret_rect(3, col).min.x;
    assert!((back - x).abs() < 8.0, "x {x} came back as {back}");
}

#[test]
fn a_selection_in_a_rendered_code_block_is_highlighted() {
    let mut rig = Rig::new();
    rig.focused = false;
    let mut e = rendered_code(&mut rig);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let rects = lay.selection_rects(Pos::new(1, 2), Pos::new(1, 6));
    assert_eq!(rects.len(), 1);
    let want = lay.caret_rect(1, 6).min.x - lay.caret_rect(1, 2).min.x;
    assert!((rects[0].width() - want).abs() < 0.5 && want > 10.0, "{} vs {want}", rects[0].width());
    assert!(!lay.selection_rects(Pos::new(1, 5), Pos::new(3, 2)).is_empty());
}

// ---- finger and mouse

fn long_note() -> Editor {
    Editor::new(&(0..80).map(|i| format!("line number {i}")).collect::<Vec<_>>().join("\n"))
}

#[test]
fn a_finger_drag_scrolls_and_a_mouse_drag_selects() {
    let mut rig = Rig::new();
    let mut e = long_note();
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let (from, to) = (Pos2::new(300.0, 400.0), Pos2::new(300.0, 100.0));
    rig.touch(&mut e, TouchPhase::Start, from);
    for k in 1..=10 {
        rig.touch(&mut e, TouchPhase::Move, from + (to - from) * (k as f32 / 10.0));
    }
    rig.touch(&mut e, TouchPhase::End, to);
    for _ in 0..5 {
        rig.frame(&mut e, vec![]);
    }
    assert!(e.scroll.pos > 100.0, "scrolled to {}", e.scroll.pos);
    assert_eq!(e.copy(), None, "no selection");
    assert_eq!(e.caret(), (0, 0), "the caret didn't move");

    let mut rig = Rig::new();
    let mut e = long_note();
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let down = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
    rig.frame(&mut e, vec![Event::PointerMoved(from)]);
    rig.frame(&mut e, vec![down(from, true)]);
    rig.frame(&mut e, vec![Event::PointerMoved(to)]);
    assert!(e.copy().is_some(), "the mouse selects");
}

#[test]
fn a_tap_places_the_caret_and_a_long_press_takes_a_word() {
    let mut rig = Rig::new();
    let mut e = Editor::new("alpha beta gamma\nsecond line");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let y = lay.lines[1].top + 4.0 - e.scroll.pos;
    let x = lay.left + 3.0;
    rig.touch(&mut e, TouchPhase::Start, Pos2::new(x, y));
    rig.touch(&mut e, TouchPhase::End, Pos2::new(x, y));
    rig.frame(&mut e, vec![]);
    assert_eq!(e.caret(), (1, 0), "a tap");
    assert_eq!(e.copy(), None);
    // Hold on "beta": 6..10 of the first line.
    let lay = layout_of(&e);
    let at = Pos2::new(lay.left + lay.caret_rect(0, 7).min.x, lay.lines[0].top + 4.0 - e.scroll.pos);
    rig.touch(&mut e, TouchPhase::Start, at);
    for _ in 0..40 {
        rig.time += 0.05;
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.copy().as_deref(), Some("beta"));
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
    if SHORTCUTS == ShortcutStyle::Ctrl {
        assert!(Editor::wants(Key::ArrowLeft, m(true, false, true)), "Ctrl+Shift+Left: a word");
        assert!(Editor::wants(Key::Home, m(true, false, false)), "Ctrl+Home");
        assert!(Editor::wants(Key::Z, m(true, false, true)), "Ctrl+Shift+Z");
        assert!(Editor::wants(Key::ArrowLeft, m(false, true, false)), "Alt+Left: a word");
        assert!(Editor::wants(Key::End, Modifiers::SHIFT), "Shift+End: select");
    }
}

/// A laid-out editor on `text`, its caret on `line`, after two frames.
fn laid_out(rig: &mut Rig, text: &str, line: usize) -> (Editor, Vec<String>) {
    let mut e = Editor::new(text);
    e.set_caret(line, 0);
    rig.frame(&mut e, vec![]);
    let shown = rig.frame(&mut e, vec![]);
    (e, shown)
}

#[test]
fn headings_are_sized_like_obsidians() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "# a\n## a\n### a\n#### a\n##### a\n###### a\nbody", 6);
    let lay = layout_of(&e);
    let sizes = [(1.618_f32, 1.2), (1.462, 1.2), (1.318, 1.3), (1.188, 1.4), (1.076, 1.5), (1.0, 1.5)];
    for (k, (scale, line)) in sizes.into_iter().enumerate() {
        let v = &lay.lines[k];
        assert!((v.pitch - 16.0 * scale * line).abs() < 1e-3, "H{} line height {}", k + 1, v.pitch);
        let galley = v.galley.as_ref().expect("text");
        let font = &galley.job.sections[0].format.font_id;
        assert!((font.size - 16.0 * scale).abs() < 1e-3, "H{} font {}", k + 1, font.size);
        assert_eq!(font.family, crate::ui::paint::bold(1.0).family, "H{} is in the bold face", k + 1);
    }
    assert!((lay.lines[6].pitch - 24.0).abs() < 1e-3, "body line height");

    // 16 points above a heading, but the first line's and one a blank line after another
    // heading; nothing below one.
    let (e, _) = laid_out(&mut rig, "# a\nbody\n## b\n\n### c\n\ntext\n\n# d", 1);
    let lay = layout_of(&e);
    let above = |n: usize| lay.lines[n].top - (lay.lines[n - 1].top + lay.lines[n - 1].height);
    assert!((lay.lines[0].top - 8.0).abs() < 1e-3, "none on the first line");
    for (n, want) in [(1, 0.0), (2, 16.0), (3, 0.0), (4, 0.0), (5, 0.0), (8, 16.0)] {
        assert!((above(n) - want).abs() < 1e-3, "line {n}: {} above, not {want}", above(n));
    }
}

#[test]
fn heading_weights_are_700_then_600() {
    assert_eq!(crate::project_notes::editor::view::heading_weight(1), 700);
    for n in 2..=6 {
        assert_eq!(crate::project_notes::editor::view::heading_weight(n), 600);
    }
}

#[test]
fn syntax_shows_on_the_caret_line_only() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "# H\n**bold** x\nplain", 2);
    assert!(!shown.iter().any(|t| t.contains('#') || t.contains("**")), "{shown:?}");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t.contains("**")), "{shown:?}");
    assert!(!shown.iter().any(|t| t.contains('#')), "{shown:?}");
    e.set_caret(0, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "# ") && shown.iter().any(|t| t == "H"), "{shown:?}");
}

#[test]
fn a_task_is_dimmed_and_struck_when_checked() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "- [x] done\n- [ ] todo\nend", 2);
    let theme = Theme::from_config(&crate::config::Config::default());
    let lay = layout_of(&e);
    let fmt = |n: usize| lay.lines[n].galley.as_ref().expect("text").job.sections[0].format.clone();
    assert_eq!(fmt(0).color, theme.text_dim);
    assert!(fmt(0).strikethrough.width > 0.0);
    assert_eq!(fmt(1).color, theme.text);
    assert_eq!(fmt(1).strikethrough.width, 0.0);
}

#[test]
fn code_fences_are_raw_with_the_caret_inside() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "```\nx\n```\nafter", 3);
    assert!(!shown.iter().any(|t| t.contains("```")), "{shown:?}");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert_eq!(shown.iter().filter(|t| t.as_str() == "```").count(), 2, "{shown:?}");
}

#[test]
fn a_rule_is_drawn_and_raw_on_its_line() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "a\n---\nb", 0);
    assert!(!shown.iter().any(|t| t.contains("---")), "{shown:?}");
    e.set_caret(1, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "---"), "{shown:?}");
}

#[test]
fn zoom_scales_every_size() {
    let note = "# Title\n\n- item\n  - nested\n> quote\n```\ncode\n```\nbody\n  - [ ] task";
    let mut rig = Rig::new();
    let (e1, _) = laid_out(&mut rig, note, 8);
    let h1 = layout_of(&e1).height;
    rig.zoom = 2.0;
    let (e2, _) = laid_out(&mut rig, note, 8);
    let lay = layout_of(&e2);
    assert!((lay.lines[8].pitch / 1.5 - 32.0).abs() < 1e-3, "the body font is 32");
    assert!((lay.height / h1 - 2.0).abs() < 0.01, "{} vs {h1}", lay.height);
    for (a, b) in layout_of(&e1).lines.iter().zip(&lay.lines) {
        assert!((b.x - 2.0 * a.x).abs() < 1.5, "x {} vs {}", b.x, a.x);
        assert!((b.top - 2.0 * a.top).abs() < 1.0, "top {} vs {}", b.top, a.top);
        assert!((b.space - 2.0 * a.space).abs() < 1e-3);
    }
    let boxed = |e: &Editor| layout_of(e).lines[9].checkbox().expect("a box");
    assert!((boxed(&e2).width() - 32.0).abs() < 1e-3);
    assert!((boxed(&e2).left() - 2.0 * boxed(&e1).left()).abs() < 1e-3);
}

/// Each line's place: its top, height and text's x.
fn places(e: &Editor) -> Vec<(f32, f32, f32)> {
    layout_of(e).lines.iter().map(|v| (v.top, v.height, v.x)).collect()
}

/// The text of each line's galley, but code's.
fn texts(e: &Editor) -> Vec<Option<String>> {
    let lines = layout_of(e).lines.iter();
    lines.map(|v| v.galley.as_ref().filter(|_| !v.kind.is_code_block()).map(|g| g.text().to_owned())).collect()
}

#[test]
fn showing_syntax_never_moves_text() {
    let note = "# One\n\n## Two\n- a\n  - b\n1. c\n- [ ] d\n  - [x] e\n> q\n```\ncode\n```\nplain **text**";
    let mut rig = Rig::new();
    rig.focused = false;
    let (mut e, _) = laid_out(&mut rig, note, 0);
    let (want_places, want_texts) = (places(&e), texts(&e));
    let markers: Vec<usize> = layout_of(&e).lines.iter().map(|v| v.marker).collect();
    rig.focused = true;
    for (line, &marker) in markers.iter().enumerate() {
        for col in [marker, 0] {
            e.set_caret(line, col);
            rig.frame(&mut e, vec![]);
            assert_eq!(places(&e), want_places, "caret at {line}:{col}");
            assert_eq!(texts(&e), want_texts, "caret at {line}:{col}");
        }
    }
}

#[test]
fn inline_syntax_shows_only_with_the_caret_in_it() {
    let mut rig = Rig::new();
    rig.focused = false;
    let (mut e, _) = laid_out(&mut rig, "some **bold** and more text", 0);
    let carets = |e: &Editor| [0, 2, 20].map(|c| layout_of(e).caret_rect(0, c).min.x);
    let (want_places, want_texts, want_carets) = (places(&e), texts(&e), carets(&e));
    rig.focused = true;
    for col in [0, 2, 20] {
        e.set_caret(0, col);
        rig.frame(&mut e, vec![]);
        assert_eq!((places(&e), texts(&e), carets(&e)), (want_places.clone(), want_texts.clone(), want_carets), "col {col}");
    }
    e.set_caret(0, 9);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "some **bold** and more text"), "{shown:?}");
}

/// The width of `text` in the body font, trailing spaces included.
fn body_width(rig: &Rig, text: &str) -> f32 {
    let font = egui::FontId::proportional(16.0);
    let galley = rig.ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE));
    galley.pos_from_cursor(egui::text::CCursor::new(text.chars().count())).min.x
}

#[test]
fn list_text_boxes_and_guides_sit_at_their_levels() {
    let mut rig = Rig::new();
    // The same three levels of bullets, numbers and tasks, nested by 2 and by 4 spaces.
    let nested = |pad: &str| {
        let line = |level: usize, marker: &str| format!("{}{marker}x", pad.repeat(level));
        let lines: Vec<String> = ["- ", "1. ", "- [ ] "].iter().flat_map(|m| (0..3).map(move |k| line(k, m))).collect();
        format!("{}\nend", lines.join("\n"))
    };
    let mut drawn = Vec::new();
    for pad in ["  ", "    "] {
        let (e, _) = laid_out(&mut rig, &nested(pad), 9);
        let lay = layout_of(&e);
        for k in 0..3 {
            let base = 36.0 * k as f32;
            for (n, want) in [(k, 12.0 + body_width(&rig, "- ")), (3 + k, 12.0 + body_width(&rig, "1. ")), (6 + k, 33.6 + body_width(&rig, " "))] {
                let v = &lay.lines[n];
                assert!((v.x - base - want).abs() < 1e-3, "line {n}: x {}, not {}", v.x, base + want);
                assert!((v.space - 1.2).abs() < 1e-3);
                let (top, bottom) = (v.top - v.space, v.top + v.height + v.space);
                let guides =
                    rig.rects.iter().filter(|r| (r.width() - 1.0).abs() < 0.01 && (r.top() - top).abs() < 0.1 && (r.bottom() - bottom).abs() < 0.1);
                let xs: Vec<f32> = guides.map(|r| r.center().x - lay.left).collect();
                assert_eq!(xs.len(), k, "line {n}: {xs:?}");
                for (j, x) in xs.iter().enumerate() {
                    assert!((x - 36.0 * j as f32 - 13.6).abs() < 0.1, "line {n}: {xs:?}");
                }
            }
            let boxed = lay.lines[6 + k].checkbox().expect("a box");
            assert!((boxed.left() - base - 13.6).abs() < 1e-3 && (boxed.width() - 16.0).abs() < 1e-3, "{boxed:?}");
        }
        drawn.push(places(&e));
    }
    assert_eq!(drawn[0], drawn[1], "2 and 4 spaces draw the same");
}

#[test]
fn a_heading_takes_its_size_as_it_is_typed() {
    let sizes = [(1.618_f32, 1.2), (1.462, 1.2), (1.318, 1.3)];
    for n in 1..=3 {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, "", 0);
        for (k, key) in "#".repeat(n).chars().chain([' ']).enumerate() {
            typed(&mut e, &key.to_string());
            rig.frame(&mut e, vec![]);
            let (scale, line) = sizes[k.min(n - 1)];
            let want = 16.0 * scale * line;
            let lay = layout_of(&e);
            let (line, col) = e.caret();
            assert!((lay.lines[0].pitch - want).abs() < 1e-3, "{n} #, key {k}: pitch {}", lay.lines[0].pitch);
            let caret = lay.caret_rect(line, col).height();
            assert!((caret - want).abs() < 0.5, "{n} #, key {k}: caret {caret}, not {want}");
        }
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
fn a_code_blocks_lines_stay_when_it_opens() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "a\n```rust\nlet x = 1;\n```\nb", 0);
    assert!(!shown.iter().any(|t| t.contains("```")), "{shown:?}");
    let closed = places(&e);
    let lay = layout_of(&e);
    assert!(lay.lines[1].galley.is_none() && lay.lines[3].galley.is_none());
    assert!((lay.lines[1].height - lay.lines[1].pitch).abs() < 1e-3 && !lay.lines[1].hidden);
    e.set_caret(2, 0);
    let shown = rig.frame(&mut e, vec![]);
    assert!(shown.iter().any(|t| t == "```rust"), "{shown:?}");
    assert_eq!(places(&e), closed);
}

#[test]
fn a_wide_marker_is_scaled_into_the_pane() {
    let mut rig = Rig::new();
    rig.width = 300.0;
    let (e, _) = laid_out(&mut rig, "###### a", 0);
    let lay = layout_of(&e);
    let start = lay.left + lay.caret_rect(0, 0).min.x;
    assert!(start >= 0.0, "the marker starts at {start}");
    assert!((lay.caret_rect(0, 7).min.x - lay.lines[0].x).abs() < 1e-3);
}

#[test]
fn an_empty_line_is_as_tall_as_a_body_line() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "text\n\nmore", 1);
    let lay = layout_of(&e);
    let (body, blank) = ((lay.lines[0].pitch, lay.lines[0].height), (lay.lines[1].pitch, lay.lines[1].height));
    assert_eq!(body, blank, "the same line height");
    let (caret_empty, caret_text) = (lay.caret_rect(1, 0), lay.caret_rect(0, 2));
    assert!((caret_empty.height() - caret_text.height()).abs() < 1e-3, "{caret_empty:?} {caret_text:?}");
    assert!((caret_empty.height() - blank.1).abs() < 1e-3);
    let (before, top) = (lay.height, lay.lines[1].top);
    typed(&mut e, "x");
    rig.frame(&mut e, vec![]);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    assert_eq!(lay.height, before, "typing on an empty line moves nothing");
    assert_eq!(lay.lines[1].top, top);
}

#[test]
fn a_new_palette_recolours_the_code() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "```rust\nlet a = 1;\n```\nafter", 3);
    colored(&mut rig, &mut e);
    let colors = |e: &Editor| {
        let galley = layout_of(e).lines[1].galley.clone().expect("code");
        galley.job.sections.iter().map(|s| s.format.color).collect::<Vec<_>>()
    };
    let new = egui::Color32::from_rgb(1, 2, 3);
    assert!(!colors(&e).contains(&new));
    rig.theme.magenta = new;
    colored(&mut rig, &mut e);
    assert!(colors(&e).contains(&new), "the keyword takes the new colour: {:?}", colors(&e));
}

#[test]
fn a_list_line_keeps_its_indent_guides_with_its_marker_shown() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "- a\n  - nested\nend", 2);
    let guide = |rig: &Rig, e: &Editor| {
        let lay = layout_of(e);
        let (x, y) = (lay.left + 13.6, lay.lines[1].top + lay.lines[1].height / 2.0);
        rig.rects.iter().any(|r| r.width() < 1.2 && (r.center().x - x).abs() < 0.5 && (r.center().y - y).abs() < 0.5)
    };
    assert!(guide(&rig, &e), "a nested line has its guide");
    e.set_caret(1, 1);
    rig.frame(&mut e, vec![]);
    assert!(layout_of(&e).lines[1].lead.is_some());
    assert!(guide(&rig, &e), "and keeps it while its marker shows");
}

#[test]
fn selected_text_takes_the_selection_foreground() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "hello world", 0);
    for _ in 0..5 {
        e.key(Key::ArrowRight, SHIFT);
    }
    rig.frame(&mut e, vec![]);
    assert!(rig.tinted.is_empty(), "unset: the text keeps its colour");
    let color = egui::Color32::from_rgb(1, 2, 3);
    rig.theme.selection_text = Some(color);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let [(c, clip)] = rig.tinted[..] else { panic!("one recoloured run: {:?}", rig.tinted) };
    assert_eq!(c, color);
    let selected = lay.selection_rects(crate::project_notes::editor::model::Pos::new(0, 0), crate::project_notes::editor::model::Pos::new(0, 5))[0];
    assert!((clip.width() - selected.width()).abs() < 1.0, "only the selected chars: {clip:?} {selected:?}");
}

#[test]
fn inline_code_sits_on_the_bodys_baseline() {
    let note = "body `code` x\n## head `code` x\n- item `code` x\n> quote `code` x\nend";
    for zoom in [1.0, 2.0] {
        let mut rig = Rig::new();
        rig.zoom = zoom;
        let (e, _) = laid_out(&mut rig, note, 4);
        let lay = layout_of(&e);
        for v in &lay.lines[..4] {
            let galley = v.galley.as_ref().expect("text");
            let row = &galley.rows[0];
            let text = galley.text();
            let at = |i: usize| &row.glyphs[i];
            let (body, code) = (at(0), at(text.find("code").expect("code")));
            assert!((body.pos.y - code.pos.y).abs() <= 0.5, "{text} at {zoom}: {} vs {}", body.pos.y, code.pos.y);
            // The drawn glyphs moved too: the `x` in the body and the code's `c` end alike.
            let bottom = |g: &egui::epaint::text::Glyph| {
                let first = g.first_vertex as usize;
                row.visuals.mesh.vertices[first..first + 4].iter().map(|v| v.pos.y).fold(f32::MIN, f32::max)
            };
            let x = at(text.chars().count() - 1);
            assert!((bottom(x) - bottom(code)).abs() <= 1.5, "{text} at {zoom}: {} vs {}", bottom(x), bottom(code));
            // The pill is the code's own font box, padded the same above and below.
            let top = v.top + row.min_y() + code.pos.y - code.font_impl_ascent;
            let middle = top + code.font_impl_height / 2.0;
            let pill = rig.rects.iter().any(|r| (r.center().y - middle).abs() < 0.1 && (r.height() - code.font_impl_height - 2.0 * zoom).abs() < 0.1);
            assert!(pill, "{text} at {zoom}: no pill around {middle}");
        }
    }
}

#[test]
fn an_arrow_shows_as_typed_only_with_the_caret_beside_it() {
    let mut rig = Rig::new();
    let (mut e, shown) = laid_out(&mut rig, "go -> on\nplain", 1);
    assert!(shown.iter().any(|t| t.contains('→')), "{shown:?}");
    assert!(!shown.iter().any(|t| t.contains("->")), "{shown:?}");
    for (col, typed) in [(0, false), (2, false), (3, true), (4, true), (5, true), (6, false)] {
        e.set_caret(0, col);
        let shown = rig.frame(&mut e, vec![]);
        assert_eq!(shown.iter().any(|t| t.contains("->")), typed, "at {col}: {shown:?}");
        assert_eq!(shown.iter().any(|t| t.contains('→')), !typed, "at {col}: {shown:?}");
    }
    assert_eq!(e.text(), "go -> on\nplain");
}

#[test]
fn columns_after_an_arrow_shown_as_typed_are_right() {
    let mut rig = Rig::new();
    let (mut e, _) = laid_out(&mut rig, "go -> on\nplain", 1);
    e.set_caret(0, 5);
    rig.frame(&mut e, vec![]);
    let lay = layout_of(&e);
    let xs: Vec<f32> = (0..=8).map(|col| lay.caret_rect(0, col).min.x).collect();
    assert!(xs.windows(2).all(|w| w[0] < w[1]), "each char has its own place: {xs:?}");
    for (col, x) in xs.iter().enumerate() {
        assert_eq!(lay.col_at(0, Vec2::new(x + 0.5, lay.lines[0].top + 2.0)), col);
    }
    // A click past it: the arrow is drawn again, and the caret is where it was clicked.
    let at = Pos2::new(lay.left + xs[7] + 0.5, lay.lines[0].top + 5.0);
    rig.click(&mut e, at);
    assert_eq!(e.caret(), (0, 7));
}

#[test]
fn a_click_and_a_selection_map_across_an_arrow() {
    let mut rig = Rig::new();
    let (e, _) = laid_out(&mut rig, "go -> on\nplain", 1);
    let lay = layout_of(&e);
    assert!(!lay.lines[0].raw, "the line is rendered");
    for col in [0, 3, 5, 6, 8] {
        let at = Vec2::new(lay.caret_rect(0, col).min.x + 0.5, lay.lines[0].top + 2.0);
        assert_eq!(lay.col_at(0, at), col);
    }
    let (from, to) = (lay.caret_rect(0, 3).min.x, lay.caret_rect(0, 5).min.x);
    assert!(to > from, "{to} vs {from}");
    let rects = lay.selection_rects(Pos::new(0, 3), Pos::new(0, 5));
    assert_eq!(rects.len(), 1);
    assert!((rects[0].width() - (to - from)).abs() < 0.5, "{} vs {}", rects[0].width(), to - from);
}

#[test]
fn code_keeps_its_arrows() {
    let mut rig = Rig::new();
    let (_, shown) = laid_out(&mut rig, "`a->b`\n\n```\nx->y\n```\n\nplain", 6);
    assert!(!shown.iter().any(|t| t.contains('→')), "{shown:?}");
}

#[test]
fn the_fonts_have_the_arrow() {
    let mut rig = Rig::new();
    rig.frame(&mut Editor::new(""), vec![]);
    for font in [egui::FontId::proportional(16.0), crate::ui::paint::bold(16.0)] {
        assert!(rig.ctx.fonts_mut(|f| f.has_glyph(&font, '→')), "{font:?}");
    }
}

#[test]
fn a_drag_selects_what_it_was_over_and_the_text_stays_under_it() {
    let link = "see [Docs](https://example.com/a/long/address) now";
    // The text, where it is pressed and dragged to, and what that selects.
    for (text, from, to, want) in [
        ("some **bold** word", 1, 11, "ome **bold**"),
        ("some **bold** word", 9, 16, "ld** wo"),
        ("some **bold** word", 16, 8, "old** wo"),
        (link, 1, 8, "ee [Doc"),
        ("go -> on `x` end", 1, 11, "o -> on `x`"),
    ] {
        let mut rig = Rig::new();
        let (mut e, _) = laid_out(&mut rig, &format!("{text}\nend"), 1);
        let lay = layout_of(&e);
        let spot = |col: usize| Pos2::new(lay.left + lay.caret_rect(0, col).min.x, lay.lines[0].top + 10.0);
        let (a, b) = (spot(from), spot(to));
        let shown = |e: &Editor| layout_of(e).lines[0].galley.as_ref().expect("text").text().to_owned();
        let before = shown(&e);
        let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: NONE };
        rig.frame(&mut e, vec![Event::PointerMoved(a), button(a, true)]);
        for k in 1..=8 {
            rig.frame(&mut e, vec![Event::PointerMoved(a + (b - a) * (k as f32 / 8.0))]);
            assert_eq!(shown(&e), before, "{text:?} while dragging");
        }
        for _ in 0..5 {
            rig.frame(&mut e, vec![]);
        }
        assert_eq!(e.copy().as_deref(), Some(want), "{text:?} held still");
        assert_eq!(shown(&e), before);
        rig.frame(&mut e, vec![button(b, false)]);
        rig.frame(&mut e, vec![]);
        assert_eq!(e.copy().as_deref(), Some(want), "{text:?} released");
        assert_eq!(shown(&e) != before, to != 16, "{text:?}: released, the syntax beside the caret shows");
    }
}

#[test]
fn a_held_finger_selects_by_words_over_still_text() {
    let mut rig = Rig::new();
    rig.touch = true;
    let (mut e, _) = laid_out(&mut rig, "some **bold** word\nend", 1);
    let lay = layout_of(&e);
    let spot = |col: usize| Pos2::new(lay.left + lay.caret_rect(0, col).min.x + 1.0, lay.lines[0].top + 10.0);
    let (a, b) = (spot(1), spot(9));
    let shown = |e: &Editor| layout_of(e).lines[0].galley.as_ref().expect("text").text().to_owned();
    rig.touch(&mut e, TouchPhase::Start, a);
    for _ in 0..40 {
        rig.frame(&mut e, vec![]);
    }
    assert_eq!(e.copy().as_deref(), Some("some"));
    for k in 1..=8 {
        rig.touch(&mut e, TouchPhase::Move, a + (b - a) * (k as f32 / 8.0));
    }
    for _ in 0..5 {
        rig.frame(&mut e, vec![]);
        assert_eq!(shown(&e), "some bold word");
    }
    assert_eq!(e.copy().as_deref(), Some("some **bold"));
    rig.touch(&mut e, TouchPhase::End, b);
    rig.frame(&mut e, vec![]);
    assert_eq!(e.copy().as_deref(), Some("some **bold"));
    assert_eq!(shown(&e), "some **bold** word");
}

#[test]
fn a_deep_list_item_keeps_room_for_its_text_at_any_zoom() {
    for marker in ["- ", "1. ", "- [ ] "] {
        for zoom in [1.0, 2.0, 3.0] {
            let mut rig = Rig::new();
            (rig.width, rig.zoom, rig.touch) = (360.0, zoom, true);
            let deep: Vec<String> = (0..8).map(|k| format!("{}{marker}item", "  ".repeat(k))).collect();
            let (mut e, _) = laid_out(&mut rig, &format!("{}\nend", deep.join("\n")), 8);
            let lay = layout_of(&e);
            for k in 0..8 {
                let v = &lay.lines[k];
                assert!(lay.width - v.x >= 0.25 * lay.width, "{marker:?} level {k}, zoom {zoom}: text from {} of {}", v.x, lay.width);
                assert!(k == 0 || v.x > lay.lines[k - 1].x, "each level is further in");
                if let Some(b) = v.checkbox() {
                    assert!(b.right() < v.x && (k == 0 || b.left() > lay.lines[k - 1].checkbox().expect("a box").left()));
                }
            }
            // What is typed in the deepest is painted in the pane.
            e.set_caret(7, deep[7].len());
            typed(&mut e, "Q");
            rig.frame(&mut e, vec![]);
            let caret = layout_of(&e).caret_rect(7, deep[7].len() + 1).left() + layout_of(&e).left;
            assert!(caret < rig.width, "{marker:?} zoom {zoom}: the caret is at {caret}");
        }
    }
}

#[test]
fn tab_nests_an_item_a_level_or_does_nothing() {
    let run = |text: &str, line: usize, mods: Modifiers| {
        let mut e = Editor::new(text);
        e.set_caret(line, 0);
        e.key(Key::Tab, mods);
        (e.text(), e.take_changed())
    };
    for text in ["- a\n  - b", "- a", "- a\n    - b", "x\n- a\n\ny"] {
        let last = text.lines().enumerate().filter(|(_, l)| l.contains("- ")).last().expect("an item").0;
        assert_eq!(run(text, last, NONE), (text.to_owned(), false), "as deep as it can be");
    }
    assert_eq!(run("- a\n- b", 1, NONE), ("- a\n  - b".to_owned(), true));
    // Beside an item nested by four, one press goes under it, and one comes out again.
    assert_eq!(run("- a\n    - b\n  - c", 2, NONE).0, "- a\n    - b\n      - c");
    assert_eq!(run("- a\n    - b", 1, SHIFT).0, "- a\n- b");
    assert_eq!(run("- a\n    - b\n        - c", 2, SHIFT).0, "- a\n    - b\n    - c");
    assert_eq!(run("- a", 0, SHIFT), ("- a".to_owned(), false));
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
