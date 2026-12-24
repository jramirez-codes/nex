//! Formatting from the keyboard.

use std::ops::Range;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::inline::{Construct, ConstructKind};
use crate::project_notes::editor::model::marking::{self, Change, line_constructs, trimmed};
use crate::project_notes::editor::model::{self, LineKind, Pos};
use nex_host::notes::UNTITLED;

/// What [`Editor::toggle_mark`] puts around text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Bold,
    Italic,
}

impl Mark {
    fn kind(self) -> ConstructKind {
        match self {
            Mark::Bold => ConstructKind::Bold,
            Mark::Italic => ConstructKind::Italic,
        }
    }

    /// The marker to use, then the one for where the first doesn't read back.
    fn markers(self) -> [&'static str; 2] {
        match self {
            Mark::Bold => ["**", "__"],
            Mark::Italic => ["*", "_"],
        }
    }
}

/// The part of one line [`Editor::toggle_mark`] works on, in chars.
struct Piece {
    line: usize,
    range: Range<usize>,
    /// Where the line's inline text starts.
    marker: usize,
    /// The constructs of the mark's kind that overlap it.
    same: Vec<Construct>,
}

impl Piece {
    fn new(line: usize, range: Range<usize>, marker: usize, found: Vec<Construct>, kind: ConstructKind) -> Piece {
        let same = found.into_iter().filter(|c| c.kind == kind && c.all.start < range.end && range.start < c.all.end);
        Piece { line, marker, same: same.collect(), range }
    }
}

/// The word the caret at `col` is in or right after, not reaching before `from`.
fn word(chars: &[char], from: usize, col: usize) -> Option<Range<usize>> {
    let is = |i: usize| i >= from && chars.get(i).is_some_and(|&c| c.is_alphanumeric() || c == '\'' || c == '_');
    let at = if is(col) { col } else { col.checked_sub(1).filter(|&i| is(i))? };
    let (mut a, mut b) = (at, at + 1);
    while a > 0 && is(a - 1) {
        a -= 1;
    }
    while is(b) {
        b += 1;
    }
    Some(a..b)
}

/// Whether `text` is one address that a link can point to.
fn is_url(text: &str) -> bool {
    let lower = text.to_lowercase();
    !text.chars().any(char::is_whitespace) && ["http://", "https://", "mailto:"].iter().any(|s| lower.len() > s.len() && lower.starts_with(s))
}

/// Whether `col` has as many stars right before it as right after: inside an empty pair.
fn in_pair(chars: &[char], col: usize) -> bool {
    let before = chars[..col].iter().rev().take_while(|&&c| c == '*').count();
    before > 0 && before == chars[col..].iter().take_while(|&&c| c == '*').count()
}

impl Editor {
    /// Put `mark` around the selection or the caret's word, or take it off.
    pub(super) fn toggle_mark(&mut self, mark: Mark) {
        let Some((first, last)) = self.selection() else { return self.toggle_at_caret(mark) };
        let kinds = model::classify(&self.lines);
        let mut pieces = Vec::new();
        for (line, &kind) in kinds.iter().enumerate().take(last.line + 1).skip(first.line) {
            if kind.is_code_block() || matches!(kind, LineKind::Rule | LineKind::Blank) {
                continue;
            }
            let marker = model::marker_len(&self.lines[line], kind);
            let chars: Vec<char> = self.lines[line].chars().collect();
            let from = if line == first.line { first.col } else { 0 };
            let to = if line == last.line { last.col } else { chars.len() };
            let range = trimmed(&chars, from.max(marker)..to.max(marker));
            if !range.is_empty() {
                let found = line_constructs(&self.lines[line], marker);
                pieces.push(Piece::new(line, range, marker, found, mark.kind()));
            }
        }
        self.toggle_pieces(mark, &pieces, true);
    }

    /// [`toggle_mark`](Self::toggle_mark) with nothing selected.
    fn toggle_at_caret(&mut self, mark: Mark) {
        let line = self.caret.line;
        let kind = model::classify(&self.lines)[line];
        if kind.is_code_block() {
            return;
        }
        let marker = self.pair_marker(line, kind);
        // Before the line's marker is no place for another one.
        let col = self.caret.col.max(marker);
        let chars: Vec<char> = self.lines[line].chars().collect();
        // A pair just put in is one, whatever stands beside it.
        if self.pair == Some((self.edits, self.caret, mark)) {
            let len = mark.markers()[0].len();
            return self.splice(col - len..col + len, "", col - len);
        }
        // A real rule is left alone; an empty pair alone on a line, or after a `*` bullet,
        // only reads as one.
        if kind == LineKind::Rule && !in_pair(&chars, col) {
            return;
        }
        // Before the constructs: an empty pair inside another can read as one itself.
        if self.remove_empty_pair(mark, marker, col) {
            return;
        }
        let found = line_constructs(&self.lines[line], marker);
        let around = found.iter().filter(|c| c.kind == mark.kind() && c.all.start <= col && col <= c.all.end);
        if let Some(range) = around.min_by_key(|c| c.all.len()).map(|c| c.all.clone()) {
            return self.toggle_pieces(mark, &[Piece::new(line, range, marker, found, mark.kind())], false);
        }
        match word(&chars, marker, col) {
            Some(range) => self.toggle_pieces(mark, &[Piece::new(line, range, marker, found, mark.kind())], false),
            None => {
                let m = mark.markers()[0];
                if marking::takes_pair(&self.lines[line], marker, col, m, m, mark.kind()) {
                    self.splice(col..col, &format!("{m}{m}"), col + m.len());
                    self.pair = Some((self.edits, self.caret, mark));
                }
            }
        }
    }

    /// Where an empty pair on `line` may go from: after its marker. A rule or a blank line is
    /// all text to it.
    fn pair_marker(&self, line: usize, kind: LineKind) -> usize {
        match kind {
            LineKind::Rule | LineKind::Blank => 0,
            _ => model::marker_len(&self.lines[line], kind),
        }
    }

    /// Mark the pieces, or with all that can be marked so already, unmark them: only the
    /// pieces themselves when `partly` (a selection), else their whole constructs.
    fn toggle_pieces(&mut self, mark: Mark, pieces: &[Piece], partly: bool) {
        let tried: Vec<(bool, Option<Change>)> = pieces
            .iter()
            .map(|p| {
                let line = &self.lines[p.line];
                let on = marking::mark(line, p.marker, p.range.clone(), &p.same, mark.kind(), mark.markers(), partly);
                (marking::covered(line, p.marker, p.range.clone(), &p.same), on)
            })
            .collect();
        // One that can't take the mark has no say.
        let off = tried.iter().any(|t| t.0) && tried.iter().all(|(marked, on)| *marked || on.is_none());
        let mut changes: Vec<(usize, Change)> = pieces
            .iter()
            .zip(tried)
            .filter_map(|(p, (marked, on))| {
                let change = if !off {
                    on
                } else if marked {
                    // Past the constructs' ends, so that they come off whole.
                    let range = if partly { p.range.clone() } else { 0..self.lines[p.line].chars().count() };
                    marking::unmark(&self.lines[p.line], p.marker, range, &p.same, mark.kind(), mark.markers())
                } else {
                    None
                };
                change.map(|c| (p.line, c))
            })
            .collect();
        // Markers selected in part can come out just as they went in.
        changes.retain(|(line, c)| c.text != self.lines[*line]);
        let (Some(first), Some(last)) = (changes.first().map(|c| c.0), changes.last().map(|c| c.0)) else { return };
        self.show_lines(first..last + 1);
        self.checkpoint();
        self.typing = false;
        for (line, change) in changes {
            for pos in std::iter::once(&mut self.caret).chain(self.anchor.as_mut()) {
                if pos.line == line {
                    pos.col = change.moved(pos.col);
                }
            }
            self.lines[line] = change.text;
        }
        self.edited();
    }

    /// Take out the empty `mark` pair the caret at `col` sits in; whether there was one.
    fn remove_empty_pair(&mut self, mark: Mark, marker: usize, col: usize) -> bool {
        let old = &self.lines[self.caret.line];
        let chars: Vec<char> = old.chars().collect();
        let m = mark.markers()[0];
        let len = m.len();
        let stars = |r: Range<usize>| r.end <= chars.len() && chars[r].iter().all(|&c| c == '*');
        if col < marker + len || !stars(col - len..col + len) {
            return false;
        }
        // Stars may stand beside it (another empty pair, a span's end): it is one when the line
        // without it takes it here.
        let bare = marking::replaced(old, col - len..col + len, "");
        if !marking::takes_pair(&bare, marker, col - len, m, m, mark.kind()) {
            return false;
        }
        // Its stars can also read as a marker of a span beside it. They are one when there is
        // less formatting without them.
        let found = line_constructs(old, marker);
        if marking::in_marker(&found, col) && line_constructs(&bare, marker).len() < found.len() {
            return false;
        }
        self.splice(col - len..col + len, "", col - len);
        true
    }

    /// Put `with` where the caret line's chars `range` are, as one undo step, and the caret
    /// at `col` with nothing selected.
    fn splice(&mut self, range: Range<usize>, with: &str, col: usize) {
        let line = self.caret.line;
        self.show_lines(line..line + 1);
        self.checkpoint();
        self.typing = false;
        self.lines[line] = marking::replaced(&self.lines[line], range, with);
        self.caret = Pos::new(line, col);
        self.anchor = None;
        self.edited();
    }

    /// Make the selection or the caret's word a link.
    pub(super) fn make_link(&mut self) {
        let (first, last) = self.selection().unwrap_or((self.caret, self.caret));
        let line = self.caret.line;
        let kind = model::classify(&self.lines)[line];
        if first.line != last.line || kind.is_code_block() {
            return;
        }
        let marker = self.pair_marker(line, kind);
        let col = self.caret.col.max(marker);
        let chars: Vec<char> = self.lines[line].chars().collect();
        if kind == LineKind::Rule && !in_pair(&chars, col) {
            return;
        }
        let found = line_constructs(&self.lines[line], marker);
        let link = found.iter().find(|c| c.kind == ConstructKind::Link && c.all.start <= first.col && last.col <= c.all.end);
        if let Some(c) = link {
            // It is one already: select its address, to type over.
            self.move_to(Pos::new(line, c.content.end + 2), false);
            self.move_to(Pos::new(line, c.all.end - 1), true);
            return;
        }
        let selected = trimmed(&chars, first.col.max(marker)..last.col.max(marker));
        match Some(selected).filter(|r| !r.is_empty()).or_else(|| word(&chars, marker, col)) {
            Some(r) => {
                if let Some((new, text)) = marking::link(&self.lines[line], marker, r, "") {
                    // Between the parens, for the address.
                    self.splice(0..chars.len(), &new, text.end + 3);
                }
            }
            // Already in an empty one: not another inside it.
            None if (1..4).any(|back| col >= back && chars[col - back..].starts_with(&['[', ']', '(', ')'])) => {}
            None => {
                if marking::takes_pair(&self.lines[line], marker, col, "[", "]()", ConstructKind::Link) {
                    self.splice(col..col, "[]()", col + 1);
                }
            }
        }
    }

    /// Tick or untick the tasks on the selected lines.
    pub(super) fn toggle_tasks(&mut self) {
        let kinds = model::classify(&self.lines);
        let tasks: Vec<(usize, bool)> = self
            .selected_lines()
            .filter_map(|line| match kinds[line] {
                LineKind::Task { checked, .. } => Some((line, checked)),
                _ => None,
            })
            .collect();
        let (Some(&(first, _)), Some(&(last, _))) = (tasks.first(), tasks.last()) else { return };
        // Any unticked one: tick those. Only when all are ticked is it unticking.
        let untick = tasks.iter().all(|&(_, checked)| checked);
        self.show_lines(first..last + 1);
        self.checkpoint();
        self.typing = false;
        for (line, checked) in tasks {
            if checked == untick {
                model::toggle_task(&mut self.lines, line);
            }
        }
        self.edited();
    }

    /// A URL pasted over selected text makes that text a link. Whether the paste is dealt
    /// with: also when the text can't be one and is kept as it is.
    pub(super) fn paste_link(&mut self, text: &str) -> bool {
        let url = text.trim();
        let Some((first, last)) = self.selection() else { return false };
        if !is_url(url) || first.line != last.line {
            return false;
        }
        let line = first.line;
        let kind = model::classify(&self.lines)[line];
        if kind.is_code_block() {
            return false;
        }
        let marker = model::marker_len(&self.lines[line], kind);
        let chars: Vec<char> = self.lines[line].chars().collect();
        let r = trimmed(&chars, first.col.max(marker)..last.col.max(marker));
        let selected: String = chars[r.clone()].iter().collect();
        // A new note's title is selected to be typed over, not to be linked; an address is
        // selected to be replaced.
        let title = line == 0 && matches!(kind, LineKind::Heading(_)) && selected == UNTITLED;
        let address = line_constructs(&self.lines[line], marker)
            .iter()
            .any(|c| c.kind == ConstructKind::Link && c.content.end + 2 <= first.col && last.col < c.all.end);
        if r.is_empty() || is_url(&selected) || title || address {
            return false;
        }
        // A paren in the address would end the link early.
        let to = url.replace('(', "%28").replace(')', "%29");
        if let Some((new, text)) = marking::link(&self.lines[line], marker, r, &to) {
            // The selection is on the caret's line, which is what `splice` edits.
            self.splice(0..chars.len(), &new, text.end + to.chars().count() + 4);
        }
        true
    }
}
