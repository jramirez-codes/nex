//! One seed's run: a random note, and random keys, edits and reloads done to it ([`Run::step`]). The
//! clicks and touches are in `gesture`.

use egui::{Key, Modifiers, Pos2};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model;
use crate::project_notes::editor::tests::rules::checks::{Allowed, State, check, check_drawn, check_markers};
use crate::project_notes::editor::tests::rules::gesture::Arrow;
use crate::project_notes::editor::tests::rules::random::{Rng, line, reloaded};
use crate::project_notes::editor::tests::{NONE, Rig, SHIFT};

const ALT: Modifiers = Modifiers { alt: true, ..Modifiers::NONE };
const COMMAND: Modifiers = Modifiers { ctrl: !cfg!(target_os = "macos"), mac_cmd: cfg!(target_os = "macos"), command: true, ..Modifiers::NONE };
const COMMAND_SHIFT: Modifiers = Modifiers { shift: true, ..COMMAND };

/// The panes and zooms a note is shown in.
const WIDTHS: [f32; 4] = [360.0, 360.0, 800.0, 1100.0];
const ZOOMS: [f32; 5] = [1.0, 1.0, 1.5, 2.0, 3.0];

/// Frames until nothing scrolls.
fn settle(rig: &mut Rig, e: &mut Editor) {
    for _ in 0..60 {
        let was = e.scroll.pos;
        rig.frame(e, vec![]);
        rig.frame(e, vec![]);
        if e.scroll.pos == was {
            return;
        }
    }
}

/// A note being worked on, with what the next step needs of the last ones.
pub(super) struct Run {
    pub(super) r: Rng,
    pub(super) rig: Rig,
    pub(super) e: Editor,
    /// Lines made so far.
    pub(super) n: usize,
    pub(super) last: Option<Pos2>,
    /// Where a run of clicks started, and on which line: a double click takes the word it first
    /// pressed, though the note scrolled between.
    pub(super) first: Option<(Pos2, usize)>,
    pub(super) arrow: Option<Arrow>,
    /// The next press is where the last one was.
    pub(super) again: bool,
}

impl Run {
    pub(super) fn new(seed: u64) -> Run {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let mut rig = Rig::new();
        rig.width = r.pick(&WIDTHS);
        rig.zoom = r.pick(&ZOOMS);
        rig.touch = rig.width == 360.0 || r.below(3) == 0;
        rig.focused = r.below(3) > 0;
        let mut n = 0;
        let mut lines: Vec<String> = (0..2 + r.below(12)).map(|_| line(&mut r, &mut n)).collect();
        if r.below(3) == 0 {
            // A list as deep as it goes.
            let marker = r.pick(&["- ", "- [ ] ", "1. "]);
            lines.extend((0..3 + r.below(5)).map(|k| format!("{}{marker}deep{k}", "  ".repeat(k))));
        }
        let mut e = Editor::new(&lines.join("\n"));
        for l in 0..lines.len() {
            if r.below(3) > 0 {
                e.toggle_fold(l);
            }
        }
        settle(&mut rig, &mut e);
        Run { r, rig, e, n, last: None, first: None, arrow: None, again: false }
    }

    /// One key; whether it can edit.
    fn key(&mut self) -> bool {
        const MOVES: [Key; 8] = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::PageUp, Key::PageDown];
        const EDITS: [(Key, Modifiers); 20] = [
            (Key::Backspace, NONE),
            (Key::Backspace, NONE),
            (Key::Backspace, NONE),
            (Key::Backspace, ALT),
            (Key::Delete, NONE),
            (Key::Delete, NONE),
            (Key::Delete, ALT),
            (Key::Enter, NONE),
            (Key::Enter, NONE),
            (Key::Tab, NONE),
            (Key::Tab, SHIFT),
            (Key::Z, COMMAND),
            (Key::Z, COMMAND),
            (Key::Z, COMMAND_SHIFT),
            (Key::ArrowUp, ALT),
            (Key::ArrowDown, ALT),
            (Key::B, COMMAND),
            (Key::I, COMMAND),
            (Key::K, COMMAND),
            (Key::Enter, COMMAND),
        ];
        if self.r.below(2) == 0 {
            let (key, mods) = if self.r.below(12) == 0 {
                (Key::A, COMMAND)
            } else {
                (self.r.pick(&MOVES), self.r.pick(&[NONE, NONE, SHIFT, ALT, COMMAND, COMMAND_SHIFT]))
            };
            self.say(&format!("{key:?} {mods:?}"));
            let caret = self.e.caret;
            self.e.key(key, mods);
            if mods.shift {
                let on = matches!(key, Key::ArrowRight | Key::ArrowDown | Key::End | Key::PageDown);
                assert!(if on { self.e.caret >= caret } else { self.e.caret <= caret }, "{key:?} took {caret:?} to {:?}", self.e.caret);
            }
            // Alt with Up or Down moves lines.
            return mods == ALT && matches!(key, Key::ArrowUp | Key::ArrowDown);
        }
        let (key, mods) = self.r.pick(&EDITS);
        self.say(&format!("{key:?} {mods:?}"));
        self.e.key(key, mods);
        true
    }

    pub(super) fn say(&self, what: &str) {
        eprintln!("  {what}  (caret {:?}, anchor {:?})", self.e.caret, self.e.anchor);
    }

    /// Put the caret somewhere, often at a line's start or end.
    fn place(&mut self) {
        let l = self.r.below(self.e.lines.len());
        let len = model::line_len(&self.e.lines, l);
        let col = [0, len, len.min(2), self.r.below(len + 1)][self.r.below(4)];
        self.e.set_caret(l, col);
    }

    /// Another zoom or pane width.
    fn resize(&mut self, was: &State) {
        if self.r.below(2) == 0 {
            self.rig.zoom = self.r.pick(&ZOOMS);
        } else {
            self.rig.width = self.r.pick(&WIDTHS);
        }
        self.say(&format!("{} wide, zoom {}", self.rig.width, self.rig.zoom));
        self.rig.frame(&mut self.e, vec![]);
        check(&self.e, was, Allowed::None);
    }

    pub(super) fn step(&mut self) {
        let was = State::of(&self.e);
        // After a click on an arrow, often one in the same place once the lines have moved.
        if self.arrow.is_some() && self.r.below(3) == 0 {
            if self.r.below(3) > 0 {
                self.resize(&was);
            } else {
                self.place();
                self.say("the caret is put somewhere");
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Edit);
            }
            settle(&mut self.rig, &mut self.e);
            self.again = true;
            let was = State::of(&self.e);
            self.gesture(&was);
            return settle(&mut self.rig, &mut self.e);
        }
        match self.r.below(23) {
            0..=4 => {
                self.rig.focused = true;
                let edits = self.key();
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, if edits { Allowed::Edit } else { Allowed::None });
            }
            5..=7 => self.type_text(&was),
            8 => {
                self.say("keys without a frame between");
                self.rig.focused = true;
                for _ in 0..2 + self.r.below(3) {
                    self.key();
                }
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Many);
            }
            9 => {
                self.place();
                self.say("the caret is put somewhere");
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Edit);
            }
            10 => {
                let what = self.r.below(5);
                self.say(&format!("menu action {what}"));
                match what {
                    0 => self.e.select_all(),
                    1 => self.e.clear_selection(),
                    2 => self.e.select_line(),
                    3 => drop(self.e.cut()),
                    _ => {
                        let text: Vec<String> = (0..1 + self.r.below(3)).map(|_| line(&mut self.r, &mut self.n)).collect();
                        // (Not a line the note can have: it would be taken for that one.)
                        let text: Vec<String> = text.into_iter().filter(|l| !l.to_lowercase().contains("same")).collect();
                        self.e.paste(&(text.join("\n") + self.r.pick(&["", "\n"])));
                    }
                }
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, if what < 3 { Allowed::None } else { Allowed::Edit });
            }
            11 => {
                let text = reloaded(&mut self.r, &self.e, &mut self.n);
                self.say(&format!("reloaded as {text:?}"));
                self.e.set_text(&text);
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Edit);
            }
            12 | 13 => self.resize(&was),
            14 => {
                self.find();
                self.rig.frame(&mut self.e, vec![]);
                check(&self.e, &was, Allowed::Many);
            }
            _ => self.gesture(&was),
        }
        settle(&mut self.rig, &mut self.e);
        check_markers(&self.rig, &self.e);
    }

    /// The search field opened, typed in and stepped through, with frames between, and closed.
    fn find(&mut self) {
        self.rig.focused = true;
        let text = self.e.text();
        self.say("find");
        self.e.key(Key::F, COMMAND);
        for _ in 0..1 + self.r.below(5) {
            match self.r.below(4) {
                0 => drop(self.e.key(Key::Enter, self.r.pick(&[NONE, SHIFT]))),
                1 => drop(self.e.key(Key::Backspace, NONE)),
                _ => self.e.insert_text(self.r.pick(&["a", "e", "d", "-", "#", "1"])),
            }
            self.rig.frame(&mut self.e, vec![]);
        }
        self.e.key(Key::Escape, NONE);
        assert_eq!(self.e.text(), text, "searching changed the note");
    }

    /// Text typed a character at a time, often on a line of its own.
    fn type_text(&mut self, was: &State) {
        self.rig.focused = true;
        if self.r.below(3) == 0 {
            let empty: Vec<usize> = (0..was.lines.len()).filter(|l| was.lines[*l].is_empty() && !was.hidden[*l]).collect();
            if !empty.is_empty() {
                self.e.set_caret(self.r.pick(&empty), 0);
            }
        }
        let text =
            self.r.pick(&["#", "##", "# ", "# T", "- ", "- a", "```", "x", " ", "->", "**b**", "`c`", "\n", "k\nl", "1. ", "> q", "- [ ] ", "---"]);
        self.say(&format!("type {text:?}"));
        let whole = self.r.below(4) == 0;
        let parts: Vec<String> = if whole { vec![text.to_owned()] } else { text.chars().map(String::from).collect() };
        for part in parts {
            let was = State::of(&self.e);
            self.e.insert_text(&part);
            self.rig.frame(&mut self.e, vec![]);
            self.rig.frame(&mut self.e, vec![]);
            check(&self.e, &was, Allowed::Edit);
            settle(&mut self.rig, &mut self.e);
            if let Some(c) = part.chars().last().filter(|c| !c.is_whitespace()) {
                check_drawn(&self.rig, &self.e, c);
            }
        }
    }
}
