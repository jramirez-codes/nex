//! Changing the text at the caret: typing, pasting and cutting, Backspace and Delete, Enter and Tab.
//! Each records its undo step first (see `undo`) and keeps the lines' ids in step with the lines.

use std::ops::Range;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{self, LineKind, Pos};

impl Editor {
    /// Delete what is selected; whether anything was.
    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        self.take_out(a, b);
        self.caret = a;
        self.anchor = None;
        true
    }

    /// Delete what is selected as one undo step; whether anything was.
    fn cut_selection(&mut self) -> bool {
        if self.selection().is_none() {
            return false;
        }
        self.checkpoint();
        self.delete_selection();
        self.typing = false;
        self.edited();
        true
    }

    /// The lines the caret or the selection is on. One the selection only reaches the start of
    /// isn't among them.
    pub(super) fn selected_lines(&self) -> Range<usize> {
        match self.selection() {
            Some((a, b)) if b.col == 0 && b.line > a.line => a.line..b.line,
            Some((a, b)) => a.line..b.line + 1,
            None => self.caret.line..self.caret.line + 1,
        }
    }

    fn kind_of_line(&self, line: usize) -> LineKind {
        model::classify(&self.lines)[line]
    }

    /// Take `a..b` out of the text. What is left of its lines is the first one, or the last when
    /// the first is gone from its start.
    fn take_out(&mut self, a: Pos, b: Pos) {
        let (a, b) = (model::clamp(&self.lines, a.min(b)), model::clamp(&self.lines, a.max(b)));
        self.fresh_taken_out(a, b);
        self.ids.drain(if a.col == 0 { a.line..b.line } else { a.line + 1..b.line + 1 });
        model::delete(&mut self.lines, a, b);
    }

    /// Put `text` in at the caret, which goes after it.
    fn put_in(&mut self, text: &str) {
        let (at, before) = (self.caret, self.lines.len());
        self.caret = model::insert(&mut self.lines, at, text);
        self.number_new(at.line, before, at.col == 0);
    }

    /// Number the lines put in where `line` was split, when there were `before` lines: after it,
    /// or before it when what it held went to the last of them.
    fn number_new(&mut self, line: usize, before: usize, above: bool) {
        let at = if above { line } else { line + 1 };
        let new = self.last_id + 1..self.last_id + 1 + (self.lines.len() - before) as u64;
        self.last_id = new.end - 1;
        self.ids.splice(at..at, new);
    }

    /// Delete `from..to` as one step, leaving the caret at `from`.
    fn delete_range(&mut self, from: Pos, to: Pos) {
        self.checkpoint();
        self.take_out(from, to);
        self.caret = from;
        self.anchor = None;
        self.typing = false;
        self.edited();
    }

    pub(super) fn backspace(&mut self, word: bool) {
        if self.cut_selection() {
            return;
        }
        let Pos { line, col } = self.caret;
        if col == 0 {
            if line > 0 {
                let prev = Pos::new(line - 1, model::line_len(&self.lines, line - 1));
                self.delete_range(prev, self.caret);
            }
            return;
        }
        let kind = self.kind_of_line(line);
        let marker = model::marker_len(&self.lines[line], kind);
        let to = if (kind.is_list() || kind == LineKind::Quote) && col == marker {
            Pos::new(line, 0)
        } else if word {
            Pos::new(line, model::word_left(&self.lines[line], col))
        } else {
            Pos::new(line, col - 1)
        };
        // Breaking an opening fence takes along the closing one that was added for it, when nothing
        // is between them. (A space after the fence can go without breaking it.)
        let next = line + 1;
        let with_added = self.added_fence.is_some()
            && self.ids.get(next).copied() == self.added_fence
            && col == model::line_len(&self.lines, line)
            && to.col < self.lines[line].trim_end().chars().count()
            && model::bare_fence(&self.lines[line])
            && model::bare_fence(&self.lines[next])
            && model::opens_block(&model::classify(&self.lines), line);
        let end = if with_added { Pos::new(next, model::line_len(&self.lines, next)) } else { self.caret };
        self.delete_range(to, end);
    }

    pub(super) fn delete_forward(&mut self, word: bool) {
        if self.cut_selection() {
            return;
        }
        let Pos { line, col } = self.caret;
        let len = model::line_len(&self.lines, line);
        let to = if col < len {
            Pos::new(line, if word { model::word_right(&self.lines[line], col) } else { col + 1 })
        } else if line + 1 < self.lines.len() {
            // It joins the next line, which a fold would hide.
            let kinds = model::classify(&self.lines);
            self.settle_folds(&kinds);
            if self.folds.is_folded(line) {
                self.folds.toggle(&self.lines, &kinds, &self.ids, self.edits, line);
            }
            Pos::new(line + 1, 0)
        } else {
            return;
        };
        self.delete_range(self.caret, to);
    }

    pub(super) fn enter(&mut self) {
        self.checkpoint();
        self.delete_selection();
        let from = self.caret.line;
        let (before, col) = (self.lines.len(), self.caret.col);
        // Before an item's text, it moves the item down.
        let kind = self.kind_of_line(from);
        let above = col == 0 || kind.is_list() && col <= model::marker_len(&self.lines[from], kind);
        self.caret = model::enter(&mut self.lines, self.caret);
        self.number_new(from, before, above);
        self.under_table = (kind.is_table() && !above).then(|| self.ids[self.caret.line]);
        self.typing = false;
        self.edited();
        self.show_lines(from..self.caret.line);
    }

    /// Tab and Shift+Tab: a list item goes one level in (nothing when no item above lets it) or out,
    /// else spaces.
    pub(super) fn tab(&mut self, outdent: bool) {
        let line = self.caret.line;
        let list = self.kind_of_line(line).is_list();
        let step = if list { 2 } else { 4 };
        if !outdent && !list {
            return self.insert_text(&" ".repeat(4));
        }
        let spaces = self.lines[line].chars().take_while(|c| *c == ' ').count();
        let kinds = model::classify(&self.lines);
        let by = match model::nesting(&self.lines, &kinds, line) {
            // To the next level in or out, however many spaces the items above are nested by.
            Some((indent, above)) => {
                let level = |indent: usize| above.iter().filter(|a| **a < indent).count();
                let now = level(indent);
                if outdent {
                    let out = (step..=spaces).step_by(step).find(|n| level(indent - n) < now);
                    out.unwrap_or(if now > 0 { spaces } else { spaces.min(step) })
                } else if now < above.len() {
                    (step..).step_by(step).find(|n| level(indent + n) > now).unwrap_or(0)
                } else {
                    0
                }
            }
            None => spaces.min(step),
        };
        if by == 0 {
            return;
        }
        // With everything selected, the caret's line can be folded away.
        self.show_lines(line..line + 1);
        self.checkpoint();
        self.typing = false;
        if outdent {
            self.lines[line].drain(..by);
        } else {
            self.lines[line].insert_str(0, &" ".repeat(by));
        }
        let shift = |p: &mut Pos| {
            if p.line == line {
                p.col = if outdent { p.col.saturating_sub(by) } else { p.col + by };
            }
        };
        shift(&mut self.caret);
        if let Some(a) = self.anchor.as_mut() {
            shift(a);
        }
        self.edited();
        // Indented, it can have become part of what is folded above it.
        self.show_lines(line..line + 1);
    }

    /// Typed text, at the caret (over the selection).
    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() || self.find_type(text) {
            return;
        }
        let one_line = !text.contains(['\n', '\r']);
        if !(self.typing && one_line && self.selection().is_none()) {
            self.checkpoint();
        }
        self.delete_selection();
        // Before the text goes in: whether it makes the line a fence.
        let may_fence = one_line && text.contains('`') && self.kind_of_line(self.caret.line) != LineKind::Fence;
        let from = self.caret.line;
        self.put_in(text);
        let closed = may_fence && self.close_fence();
        // A word stays open for more; a space after it closes the step.
        self.typing = one_line && !text.chars().all(char::is_whitespace);
        self.edited();
        if closed {
            self.show_lines(from..from + 2);
        } else if !one_line {
            self.show_lines(from..self.caret.line);
        }
    }

    /// The caret's line just became a fence: when that opens a block nothing closes, put the
    /// closing fence on the line below; whether it did. A fence typed by hand right above a bare
    /// closing one takes that one's place.
    fn close_fence(&mut self) -> bool {
        let line = self.caret.line;
        let text = &self.lines[line];
        let rest = text.trim_start();
        let indent = text[..text.len() - rest.len()].to_owned();
        let typed_one = rest.strip_prefix("```").is_some_and(|after| !after.contains('`'));
        if !typed_one || self.caret.col != model::line_len(&self.lines, line) {
            return false;
        }
        let kinds = model::classify(&self.lines);
        if kinds.iter().filter(|k| **k == LineKind::Fence).count() % 2 == 0 {
            return false;
        }
        let caret = self.caret;
        if model::opens_block(&kinds, line) {
            self.put_in(&format!("\n{indent}```"));
            self.added_fence = Some(self.ids[line + 1]);
            self.caret = caret;
            return true;
        }
        let next = line + 1;
        if model::bare_fence(&self.lines[line]) && self.lines.get(next).is_some_and(|l| model::bare_fence(l)) {
            self.take_out(caret, Pos::new(next, model::line_len(&self.lines, next)));
        }
        false
    }

    /// Pasted text, at the caret (over the selection); newlines make lines. They split
    /// plainly, so a pasted list stays as it was.
    pub fn paste(&mut self, text: &str) {
        if text.is_empty() || self.find_type(text) || self.paste_link(text) {
            return;
        }
        self.checkpoint();
        self.delete_selection();
        let from = self.caret.line;
        self.put_in(text);
        self.typing = false;
        self.edited();
        self.show_lines(from..self.caret.line);
    }

    /// The selected text, if anything is selected.
    pub fn copy(&self) -> Option<String> {
        let (a, b) = self.selection()?;
        Some(model::range_text(&self.lines, a, b))
    }

    /// The selected text, taken out.
    pub fn cut(&mut self) -> Option<String> {
        // The note isn't edited while the search field is open.
        if self.finding() {
            return None;
        }
        let text = self.copy()?;
        self.cut_selection();
        Some(text)
    }
}
