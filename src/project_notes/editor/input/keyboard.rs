//! The keys the editor takes ([`Editor::wants`]) and what each does ([`Editor::key`]), with the caret
//! moves: by char and word, by visual row and page, and to a row's or the note's ends.

use egui::{Key, Modifiers};

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::formatting::Mark;
use crate::project_notes::editor::model::{self, Pos};

/// How much of the view a page up or down keeps in sight, and the least it moves.
const PAGE_OVERLAP: f32 = 40.0;
const PAGE_MIN: f32 = 40.0;
/// A page in lines, before anything was laid out.
const PAGE_LINES: usize = 20;

impl Editor {
    fn horizontal(&mut self, right: bool, extend: bool, word: bool) {
        if !extend && let Some((a, b)) = self.selection() {
            let to = self.in_sight(if right { b } else { a });
            return self.move_to(to, false);
        }
        let Pos { line, col } = self.caret;
        let len = model::line_len(&self.lines, line);
        let to = match (right, col, len) {
            (false, 0, _) => self.line_beside(line, false).map_or(self.caret, |l| Pos::new(l, model::line_len(&self.lines, l))),
            (false, _, _) => Pos::new(line, if word { model::word_left(&self.lines[line], col) } else { col - 1 }),
            (true, c, l) if c >= l => self.line_beside(line, true).map_or(self.caret, |l| Pos::new(l, 0)),
            (true, _, _) => Pos::new(line, if word { model::word_right(&self.lines[line], col) } else { col + 1 }),
        };
        self.move_to(to, extend);
    }

    /// Up or Down by a visual row (`rows` of them), or a page.
    fn vertical(&mut self, dir: i32, extend: bool, page: bool) {
        // (With everything selected, the caret can be folded away.)
        let caret = if extend { self.caret } else { self.in_sight(self.caret) };
        let mut x = self.pref_x;
        let hidden = self.hidden_lines();
        let last = hidden.iter().rposition(|h| !h).unwrap_or(0);
        // Whether it goes below the last line in sight.
        let mut past = false;
        let to = match self.fresh() {
            Some(l) => {
                let here = l.caret_rect(caret.line, caret.col);
                let want = x.unwrap_or(here.min.x);
                x = Some(want);
                if page {
                    let y = here.center().y + dir as f32 * (self.view_h - PAGE_OVERLAP).max(PAGE_MIN);
                    past = l.lines.get(last).is_some_and(|v| y > v.top + v.height);
                    l.at(want, y)
                } else {
                    l.vertical(caret, dir, want)
                }
            }
            None => {
                let by = if page { PAGE_LINES } else { 1 };
                let shown = |l: &usize| !hidden[*l];
                let line = if dir < 0 {
                    (0..caret.line).rev().filter(shown).take(by).last()
                } else {
                    (caret.line + 1..hidden.len()).filter(shown).take(by).last()
                };
                line.map(|line| Pos::new(line, caret.col.min(model::line_len(&self.lines, line))))
            }
        };
        // Nothing further that way (a page lands on the last row it has, maybe behind the caret):
        // the note's start, or the end of what is in sight.
        let to = to.filter(|to| if dir < 0 { *to < caret } else { *to > caret });
        past |= to.is_none();
        let to = to.unwrap_or_else(|| if dir < 0 { Pos::default() } else { Pos::new(last, model::line_len(&self.lines, last)) });
        // A selection going on past that takes what is folded there too.
        let to = if extend && dir > 0 && past && last + 1 < self.lines.len() { self.end() } else { to };
        self.move_to(to, extend);
        self.pref_x = x;
    }

    /// Home and End: the visual row's ends, or the document's.
    fn home_end(&mut self, end: bool, extend: bool, doc: bool) {
        let Pos { line, col } = if extend { self.caret } else { self.in_sight(self.caret) };
        let to = if doc {
            match end {
                false => Pos::default(),
                // A selection takes what is folded too, as selecting everything does.
                true if extend => self.end(),
                true => self.in_sight(self.end()),
            }
        } else {
            let bounds = self.fresh().and_then(|l| l.row_bounds(line, col));
            let (first, last) = bounds.unwrap_or((0, model::line_len(&self.lines, line)));
            Pos::new(line, if end { last } else { first })
        };
        self.move_to(to, extend);
    }

    /// Whether the editor takes `key` with `modifiers` (see [`key`](Self::key)): exactly its
    /// own combinations, so the app's (Ctrl+Alt+arrows to move the focus, Alt+Shift+arrows
    /// to swap panes, Ctrl+PageUp/PageDown and Ctrl+Tab for tabs, …) still reach the app from
    /// a note. Where a text editor's usual keys are also the app's (Ctrl+Shift+Left/Right,
    /// tabs; Shift+Home/End/PageUp/PageDown, scrolling), a note selects text with them.
    pub fn wants(key: Key, modifiers: Modifiers) -> bool {
        let m = modifiers;
        let plain = !m.ctrl && !m.alt && !m.command && !m.mac_cmd;
        match key {
            Key::ArrowLeft | Key::ArrowRight | Key::Backspace | Key::Delete => plain || word_key(m),
            Key::ArrowUp | Key::ArrowDown => plain || line_key(m),
            Key::PageUp | Key::PageDown | Key::Tab => plain,
            Key::Home | Key::End => plain || command_key(m),
            Key::Enter => plain || command_key(m) && !m.shift,
            Key::A | Key::Y | Key::F | Key::B | Key::I | Key::K => command_key(m) && !m.shift,
            Key::Z => command_key(m),
            _ => false,
        }
    }

    /// A key for the editor (arrows, Home/End, Enter, Backspace, Delete, Tab, Ctrl+A, …),
    /// when it [`wants`](Self::wants) it, or for the search field while that is open. Returns
    /// whether it used it.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        if let Some(used) = self.find_key(key, modifiers) {
            return used;
        }
        if !Editor::wants(key, modifiers) {
            return false;
        }
        let m = modifiers;
        let word = word_key(m);
        let command = command_key(m);
        match key {
            Key::ArrowLeft => self.horizontal(false, m.shift, word),
            Key::ArrowRight => self.horizontal(true, m.shift, word),
            Key::ArrowUp | Key::ArrowDown if line_key(m) => self.move_lines(key == Key::ArrowDown),
            Key::ArrowUp => self.vertical(-1, m.shift, false),
            Key::ArrowDown => self.vertical(1, m.shift, false),
            Key::PageUp => self.vertical(-1, m.shift, true),
            Key::PageDown => self.vertical(1, m.shift, true),
            Key::Home => self.home_end(false, m.shift, command),
            Key::End => self.home_end(true, m.shift, command),
            Key::Backspace => self.backspace(word),
            Key::Delete => self.delete_forward(word),
            Key::Enter if command => self.toggle_tasks(),
            Key::Enter => self.enter(),
            Key::B => self.toggle_mark(Mark::Bold),
            Key::I => self.toggle_mark(Mark::Italic),
            Key::K => self.make_link(),
            Key::F => self.open_find(),
            Key::Tab => self.tab(m.shift),
            Key::A => {
                self.anchor = Some(Pos::default());
                self.caret = self.end();
                self.typing = false;
            }
            Key::Z if m.shift => self.redo(),
            Key::Z => self.undo(),
            Key::Y => self.redo(),
            _ => return false,
        }
        true
    }
}

/// The modifier that moves a word at a time: Ctrl, with Shift or not, or Alt without it
/// (Alt+Shift+arrows swap panes); Option on macOS.
fn word_key(m: Modifiers) -> bool {
    match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => (m.ctrl && !m.alt || m.alt && !m.ctrl && !m.shift) && !m.mac_cmd,
        crate::platform::ShortcutStyle::Cmd => m.alt && !m.ctrl && !m.mac_cmd,
    }
}

/// The command modifier (Ctrl, Cmd on macOS), with nothing else but Shift.
fn command_key(m: Modifiers) -> bool {
    match crate::platform::SHORTCUTS {
        crate::platform::ShortcutStyle::Ctrl => m.ctrl && !m.alt && !m.mac_cmd,
        crate::platform::ShortcutStyle::Cmd => m.mac_cmd && !m.alt && !m.ctrl,
    }
}

/// Moving lines up and down: Alt (Option on macOS) alone.
fn line_key(m: Modifiers) -> bool {
    m.alt && !m.shift && !m.ctrl && !m.command && !m.mac_cmd
}
