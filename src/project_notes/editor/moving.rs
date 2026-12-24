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
        // The empty line after a final newline stays where it is: the note goes on ending in one.
        let len = self.lines.len() - usize::from(self.lines.len() > 1 && self.lines.last().is_some_and(String::is_empty));
        if self.selected_lines().start >= len {
            return;
        }
        let hidden = self.folds.hidden(&self.lines, &kinds);
        let (block, indent) = self.block(&kinds, &hidden, len);
        let level = self.folded_level(&kinds, block.clone(), len);
        let Range { start, end } = block;
        let sections = if len < self.lines.len() { self.folded_sections(len) } else { Vec::new() };
        // The lines that change places (`span`, turned left by `by`), and where the block
        // starts afterwards.
        let (span, by, to) = if down {
            if end == len {
                return;
            }
            let after = match level {
                // A heading out of sight is in a folded section, which is gone past whole.
                Some(n) => (end + 1..len).find(|&p| !hidden[p] && ends_section(kinds[p], n)).unwrap_or(len),
                None => self.past_next(&kinds, &hidden, start..end, indent).min(len),
            };
            (start..after, end - start, start + after - end)
        } else {
            if start == 0 {
                return;
            }
            let dest = match level {
                Some(n) => (0..start).rev().find(|&p| !hidden[p] && ends_section(kinds[p], n)),
                None => Some(self.before_previous(&kinds, &hidden, start..end, indent)),
            };
            let Some(dest) = dest else { return };
            (dest..end, start - dest, dest)
        };
        // What is code stays code, and nothing else becomes it: a move past a fence nothing closes
        // would swallow lines, and items would be items no more. Only lines from inside a block
        // move in and out of it, and a fence moved alone resizes its block.
        let inside = kinds[start..end].iter().all(|k| *k == LineKind::Code) || (end - start == 1 && kinds[start] == LineKind::Fence);
        if !inside && self.changes_code(&kinds, span.clone(), by) {
            return;
        }
        self.checkpoint_folds();
        self.lines[span.clone()].rotate_left(by);
        self.ids[span].rotate_left(by);
        // A blank line moved last would read as the final newline: give it one of its own.
        if len == self.lines.len() && self.lines.last().is_some_and(String::is_empty) {
            self.last_id += 1;
            self.lines.push(String::new());
            self.ids.push(self.last_id);
        }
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
        // A section moved to the bottom takes in the empty last line, which was in sight, so its
        // fold opened though it holds what it did.
        let kept = |(id, under): &(u64, Vec<u64>)| {
            let line = self.ids.iter().position(|i| i == id);
            line.is_some_and(|l| self.section(l, len) == *under).then_some(*id)
        };
        let again: Vec<u64> = sections.iter().filter_map(kept).collect();
        self.refold(&again);
    }

    /// Whether turning `span` left by `by` would make any line code, or no longer code.
    fn changes_code(&self, kinds: &[LineKind], span: Range<usize>, by: usize) -> bool {
        let mut lines = self.lines.clone();
        lines[span.clone()].rotate_left(by);
        let mut were: Vec<bool> = kinds.iter().map(|k| k.is_code_block()).collect();
        were[span].rotate_left(by);
        model::classify(&lines).iter().map(|k| k.is_code_block()).ne(were)
    }

    /// The ids of the lines folding `line` hides, the empty one from `len` on aside.
    fn section(&self, line: usize, len: usize) -> Vec<u64> {
        let kinds = model::classify(&self.lines);
        let range = fold_range(&self.lines, &kinds, line);
        range.map_or(Vec::new(), |r| self.ids[r.start..r.end.min(len)].to_vec())
    }

    /// The folded lines, each with what is under it.
    fn folded_sections(&mut self, len: usize) -> Vec<(u64, Vec<u64>)> {
        let folded = self.folded_ids();
        let lines = (0..len).filter(|&l| folded.contains(&self.ids[l]));
        lines.map(|l| (self.ids[l], self.section(l, len))).collect()
    }

    /// The lines that move together, none from `len` on, and, when the first is a list item, how
    /// far in the outermost of their items is.
    fn block(&self, kinds: &[LineKind], hidden: &[bool], len: usize) -> (Range<usize>, Option<usize>) {
        let Range { mut start, mut end } = self.selected_lines();
        end = end.min(len);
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
        while end < len && hidden[end] {
            end += 1;
        }
        // An item holding a fence nothing closes reaches the text's end, the empty line too.
        let end = end.min(len);
        let items = (start..end).filter(|&i| kinds[i].is_list());
        let indent = items.map(|i| indent_of(&self.lines[i])).min().filter(|_| kinds[start].is_list());
        (start..end, indent)
    }

    /// The level of the outermost folded heading in `block` whose section ends where the block
    /// does. What follows it must go on ending that section, or the heading would lose it.
    fn folded_level(&self, kinds: &[LineKind], block: Range<usize>, len: usize) -> Option<u8> {
        let end = block.end;
        block.into_iter().find_map(|line| match kinds[line] {
            LineKind::Heading(n) if self.folds.is_folded(line) => fold_range(&self.lines, kinds, line).filter(|r| r.end.min(len) == end).map(|_| n),
            _ => None,
        })
    }

    /// Where a block goes when it moves up: over one line in sight, or, for an item, over the
    /// whole item above it, so it neither adopts nor loses a sub-bullet. A fenced block or table
    /// is gone over whole.
    fn before_previous(&self, kinds: &[LineKind], hidden: &[bool], block: Range<usize>, indent: Option<usize>) -> usize {
        let start = block.start;
        let shown = |mut line: usize| {
            while hidden[line] {
                line -= 1;
            }
            line
        };
        let mut dest = shown(start - 1);
        if let Some(indent) = indent {
            for line in (0..start).rev() {
                let width = indent_of(&self.lines[line]);
                if kinds[line].is_list() && width == indent {
                    let end = fold_range(&self.lines, kinds, line).map_or(line + 1, |r| r.end);
                    if end == start || line + 1 == start {
                        dest = dest.min(line);
                        break;
                    }
                }
                // Code is as far in as it was typed, which says nothing of the items around it,
                // and so are a table's lines below its first.
                let typed = matches!(kinds[line], LineKind::Blank | LineKind::Code | LineKind::TableRule | LineKind::TableRow);
                if !typed && width <= indent {
                    break;
                }
            }
        }
        fence_passed(kinds, block, dest).map_or(dest, |r| shown(r.start))
    }

    /// Where the lines a block moves down past stop: one line, a whole fenced block or table, or
    /// the whole item below an item, and everything a fold hides there.
    fn past_next(&self, kinds: &[LineKind], hidden: &[bool], block: Range<usize>, indent: Option<usize>) -> usize {
        let end = block.end;
        let item = kinds[end].is_list() && indent == Some(indent_of(&self.lines[end]));
        let range = fence_passed(kinds, block, end).or_else(|| if item { fold_range(&self.lines, kinds, end) } else { None });
        let mut after = range.map_or(end + 1, |r| r.end);
        while after < self.lines.len() && hidden[after] {
            after += 1;
        }
        after
    }
}

/// The fenced block or table `line` is in, when `block` moving past that line has to go past all
/// of it: a block inside it would leave its sub-bullets behind, or split the table. One that
/// starts in code goes line by line, as does a row within its own table.
fn fence_passed(kinds: &[LineKind], block: Range<usize>, line: usize) -> Option<Range<usize>> {
    if kinds[block.start] == LineKind::Code || !(kinds[line].is_code_block() || kinds[line].is_table()) {
        return None;
    }
    let fenced = model::block(kinds, line);
    (fenced.end <= block.start || fenced.start >= block.end).then_some(fenced)
}

/// Whether a line of `kind` ends the section under a folded heading of `level`.
fn ends_section(kind: LineKind, level: u8) -> bool {
    matches!(kind, LineKind::Heading(n) if n <= level)
}
