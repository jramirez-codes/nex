//! Moving lines up and down.

use std::ops::Range;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold::{fold_range, indent_of};
use crate::project_notes::editor::model::{self, LineKind, Pos};

impl Editor {
    /// Move the selected lines (or the caret's) up or down, as one undo step. A list item takes
    /// its sub-bullets along, and a folded line what it hides.
    pub(super) fn move_lines(&mut self, down: bool) {
        let kinds = model::classify(&self.lines);
        self.settle_folds(&kinds);
        let hidden = self.folds.hidden(&self.lines, &kinds);
        let (block, indent) = self.block(&kinds, &hidden);
        let Range { start, end } = block;
        // Where the block starts afterwards.
        let to = if down {
            if end == self.lines.len() {
                return;
            }
            let after = self.past_next(&kinds, &hidden, end, indent);
            self.checkpoint();
            self.lines[start..after].rotate_right(after - end);
            self.ids[start..after].rotate_right(after - end);
            start + (after - end)
        } else {
            if start == 0 {
                return;
            }
            let dest = self.before_previous(&kinds, &hidden, start, indent);
            self.checkpoint();
            self.lines[dest..end].rotate_left(start - dest);
            self.ids[dest..end].rotate_left(start - dest);
            dest
        };
        let lines = &self.lines;
        // Past the last line is where a selection ending at column 0 lands when its lines move to
        // the bottom: the end of that line, not its start, keeps them selected.
        let shift = |p: Pos| {
            let line = p.line + to - start;
            let col = if line < lines.len() { p.col } else { usize::MAX };
            model::clamp(lines, Pos::new(line, col))
        };
        (self.caret, self.anchor) = (shift(self.caret), self.anchor.map(shift));
        self.typing = false;
        self.edited();
        self.show_lines(to..to + 1);
    }

    /// The lines that move together, and, when the first is a list item, how far in the outermost
    /// of their items is.
    fn block(&self, kinds: &[LineKind], hidden: &[bool]) -> (Range<usize>, Option<usize>) {
        let Range { mut start, mut end } = self.selected_lines();
        while hidden[start] {
            start -= 1;
        }
        // The end grows as the items it takes in bring their own sub-bullets.
        let mut line = start;
        while line < end {
            if kinds[line].is_list() {
                end = end.max(fold_range(&self.lines, kinds, line).map_or(end, |r| r.end));
            }
            line += 1;
        }
        while end < self.lines.len() && hidden[end] {
            end += 1;
        }
        let items = (start..end).filter(|&i| kinds[i].is_list());
        let indent = items.map(|i| indent_of(&self.lines[i])).min().filter(|_| kinds[start].is_list());
        (start..end, indent)
    }

    /// Where a block starting at `start` goes when it moves up: over one line in sight, or, for
    /// an item, over the whole item above it, so it neither adopts nor loses a sub-bullet.
    fn before_previous(&self, kinds: &[LineKind], hidden: &[bool], start: usize, indent: Option<usize>) -> usize {
        let mut dest = start - 1;
        while hidden[dest] {
            dest -= 1;
        }
        let Some(indent) = indent else { return dest };
        for line in (0..start).rev() {
            let width = indent_of(&self.lines[line]);
            if kinds[line].is_list() && width == indent {
                let end = fold_range(&self.lines, kinds, line).map_or(line + 1, |r| r.end);
                if end == start || line + 1 == start {
                    return dest.min(line);
                }
            }
            if kinds[line] != LineKind::Blank && width <= indent {
                break;
            }
        }
        dest
    }

    /// Where the lines a block ending at `end` moves down past stop: one line, or the whole item
    /// below an item, and everything a fold hides there.
    fn past_next(&self, kinds: &[LineKind], hidden: &[bool], end: usize, indent: Option<usize>) -> usize {
        let item = kinds[end].is_list() && indent == Some(indent_of(&self.lines[end]));
        let range = if item { fold_range(&self.lines, kinds, end) } else { None };
        let mut after = range.map_or(end + 1, |r| r.end);
        while after < self.lines.len() && hidden[after] {
            after += 1;
        }
        after
    }
}
