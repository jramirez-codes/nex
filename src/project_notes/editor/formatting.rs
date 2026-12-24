//! Formatting from the keyboard.

use std::ops::Range;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::inline::{Construct, ConstructKind, constructs};
use crate::project_notes::editor::model::{self, LineKind, Pos};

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
    /// The constructs of the mark's kind that overlap it.
    same: Vec<Construct>,
}

/// A line's new content, and how its columns move.
struct Change {
    line: usize,
    text: String,
    /// The old columns of the chars taken out.
    removed: Vec<usize>,
    /// What got a marker around it (as columns once `removed` is gone), and the marker's length.
    wrapped: Option<(Range<usize>, usize)>,
}

impl Change {
    /// Where `col` is now: on the same char, and inside the markers when at their edge.
    fn moved(&self, col: usize) -> usize {
        let col = col - self.removed.iter().filter(|&&r| r < col).count();
        match &self.wrapped {
            Some((at, len)) if col > at.end => col + 2 * len,
            Some((at, len)) if col >= at.start => col + len,
            _ => col,
        }
    }
}

/// The constructs of a line's text, as columns of the whole line. The marker isn't inline text.
fn line_constructs(line: &str, marker: usize) -> Vec<Construct> {
    let body: String = line.chars().skip(marker).collect();
    let shift = |r: Range<usize>| r.start + marker..r.end + marker;
    constructs(&body).into_iter().map(|c| Construct { kind: c.kind, all: shift(c.all), content: shift(c.content) }).collect()
}

/// `range` without the white space at its ends.
fn trimmed(chars: &[char], range: Range<usize>) -> Range<usize> {
    let (mut a, mut b) = (range.start, range.end.max(range.start));
    while a < b && chars[a].is_whitespace() {
        a += 1;
    }
    while b > a && chars[b - 1].is_whitespace() {
        b -= 1;
    }
    a..b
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

/// The columns of `range` that are no construct's markers (a link's address counts as one).
fn shown(found: &[Construct], range: Range<usize>) -> Vec<usize> {
    let marker = |i: usize| found.iter().any(|c| c.all.contains(&i) && !c.content.contains(&i));
    range.filter(|&i| !marker(i)).collect()
}

/// Each construct of `found` as its kind and the text it shows.
fn read(line: &str, found: &[Construct]) -> Vec<(ConstructKind, String)> {
    let chars: Vec<char> = line.chars().collect();
    let text = |c: &Construct| shown(found, c.content.clone()).into_iter().map(|i| chars[i]).collect();
    found.iter().map(|c| (c.kind, text(c))).collect()
}

/// Whether `new` reads as `old` with `kind` put over `at`: that construct is there, and every
/// other one is of the same kind over the same text. `gone` are the ones taken out.
fn reads_back(old: &str, new: &str, marker: usize, kind: ConstructKind, at: Range<usize>, gone: &[Construct]) -> bool {
    let (before, after) = (line_constructs(old, marker), line_constructs(new, marker));
    let over = shown(&after, at);
    let Some(made) = after.iter().position(|c| c.kind == kind && shown(&after, c.content.clone()) == over) else {
        return false;
    };
    let mut others = read(new, &after);
    others.remove(made);
    let kept = before.iter().zip(read(old, &before)).filter(|(c, _)| !gone.contains(c)).map(|(_, r)| r);
    kept.eq(others)
}

/// `piece` of `line` with its constructs' markers taken out, and `mark` put around what is
/// left of it when `wrap`.
fn change(line: &str, marker: usize, piece: &Piece, mark: Mark, wrap: bool) -> Change {
    let mut removed: Vec<usize> = piece.same.iter().flat_map(|c| (c.all.start..c.content.start).chain(c.content.end..c.all.end)).collect();
    removed.sort_unstable();
    removed.dedup();
    let bare: Vec<char> = line.chars().enumerate().filter(|(i, _)| !removed.contains(i)).map(|(_, c)| c).collect();
    let mut change = Change { line: piece.line, text: bare.iter().collect(), removed, wrapped: None };
    if !wrap {
        return change;
    }
    let start = piece.same.iter().map(|c| c.all.start).fold(piece.range.start, usize::min);
    let end = piece.same.iter().map(|c| c.all.end).fold(piece.range.end, usize::max);
    let at = change.moved(start)..change.moved(end);
    let put = |m: &str| {
        let part = |r: Range<usize>| bare[r].iter().collect::<String>();
        format!("{}{m}{}{m}{}", part(0..at.start), part(at.clone()), part(at.end..bare.len()))
    };
    let [first, second] = mark.markers();
    let inside = at.start + first.len()..at.end + first.len();
    let fits = |m: &str| reads_back(line, &put(m), marker, mark.kind(), inside.clone(), &piece.same);
    let chosen = if !fits(first) && fits(second) { second } else { first };
    change.text = put(chosen);
    change.wrapped = Some((at, chosen.len()));
    change
}

/// Whether `text` is one address that a link can point to.
fn is_url(text: &str) -> bool {
    let lower = text.to_lowercase();
    !text.chars().any(char::is_whitespace) && ["http://", "https://", "mailto:"].iter().any(|s| lower.len() > s.len() && lower.starts_with(s))
}

impl Editor {
    /// Put `mark` around the selection or the caret's word, or take it off.
    pub(super) fn toggle_mark(&mut self, mark: Mark) {
        let kinds = model::classify(&self.lines);
        let selection = self.selection();
        let (first, last) = selection.unwrap_or((self.caret, self.caret));
        let mut pieces = Vec::new();
        for (line, &kind) in kinds.iter().enumerate().take(last.line + 1).skip(first.line) {
            if kind.is_code_block() || matches!(kind, LineKind::Rule | LineKind::Blank) {
                continue;
            }
            let marker = model::marker_len(&self.lines[line], kind);
            let chars: Vec<char> = self.lines[line].chars().collect();
            let found = line_constructs(&self.lines[line], marker);
            let range = if selection.is_some() {
                let from = if line == first.line { first.col } else { 0 };
                let to = if line == last.line { last.col } else { chars.len() };
                trimmed(&chars, from.max(marker)..to.max(marker))
            } else {
                // Before the line's marker is no place for another one.
                let col = self.caret.col.max(marker);
                let around = found.iter().filter(|c| c.kind == mark.kind() && c.all.start <= col && col <= c.all.end);
                if let Some(c) = around.min_by_key(|c| c.all.len()) {
                    c.all.clone()
                } else if self.remove_empty_pair(mark, marker, col) {
                    return;
                } else if let Some(word) = word(&chars, marker, col) {
                    word
                } else {
                    return self.insert_pair(mark, col);
                }
            };
            if range.is_empty() {
                continue;
            }
            let same = found.into_iter().filter(|c| c.kind == mark.kind() && c.all.start < range.end && range.start < c.all.end);
            pieces.push(Piece { line, same: same.collect(), range });
        }
        if pieces.is_empty() {
            return;
        }
        let marked = pieces.iter().all(|p| {
            let chars: Vec<char> = self.lines[p.line].chars().collect();
            p.range.clone().all(|i| chars[i].is_whitespace() || p.same.iter().any(|c| c.all.contains(&i)))
        });
        let mut changes: Vec<Change> = pieces
            .iter()
            .map(|p| {
                let marker = model::marker_len(&self.lines[p.line], kinds[p.line]);
                change(&self.lines[p.line], marker, p, mark, !marked)
            })
            .collect();
        // Markers selected in part can come out just as they went in.
        changes.retain(|c| c.text != self.lines[c.line]);
        if changes.is_empty() {
            return;
        }
        self.show_lines(first.line..last.line + 1);
        self.checkpoint();
        self.typing = false;
        for change in changes {
            for pos in std::iter::once(&mut self.caret).chain(self.anchor.as_mut()) {
                if pos.line == change.line {
                    pos.col = change.moved(pos.col);
                }
            }
            self.lines[change.line] = change.text;
        }
        self.edited();
    }

    /// Take out the empty `mark` pair the caret at `col` sits in; whether there was one.
    fn remove_empty_pair(&mut self, mark: Mark, marker: usize, col: usize) -> bool {
        let chars: Vec<char> = self.lines[self.caret.line].chars().collect();
        let before = chars[marker..col].iter().rev().take_while(|&&c| c == '*').count();
        let after = chars[col..].iter().take_while(|&&c| c == '*').count();
        // Three stars are both pairs; two are bold only, one italic only.
        let len = mark.markers()[0].len();
        if before != after || (before != len && before != 3) {
            return false;
        }
        self.splice(col - len..col + len, "", col - len);
        true
    }

    /// An empty `mark` pair at `col`, the caret in its middle.
    fn insert_pair(&mut self, mark: Mark, col: usize) {
        let m = mark.markers()[0];
        self.splice(col..col, &format!("{m}{m}"), col + m.len());
    }

    /// Put `with` where the caret line's chars `range` are, as one undo step, and the caret
    /// at `col` with nothing selected.
    fn splice(&mut self, range: Range<usize>, with: &str, col: usize) {
        let line = self.caret.line;
        self.show_lines(line..line + 1);
        self.checkpoint();
        self.typing = false;
        let chars: Vec<char> = self.lines[line].chars().collect();
        let part = |r: Range<usize>| chars[r].iter().collect::<String>();
        self.lines[line] = format!("{}{with}{}", part(0..range.start), part(range.end..chars.len()));
        self.caret = Pos::new(line, col);
        self.anchor = None;
        self.edited();
    }

    /// Make the selection or the caret's word a link.
    pub(super) fn make_link(&mut self) {
        let (first, last) = self.selection().unwrap_or((self.caret, self.caret));
        let line = self.caret.line;
        let kind = model::classify(&self.lines)[line];
        if first.line != last.line || kind.is_code_block() || kind == LineKind::Rule {
            return;
        }
        let marker = model::marker_len(&self.lines[line], kind);
        let found = line_constructs(&self.lines[line], marker);
        let link = found.iter().find(|c| c.kind == ConstructKind::Link && c.all.start <= first.col && last.col <= c.all.end);
        if let Some(c) = link {
            // It is one already: select its address, to type over.
            self.move_to(Pos::new(line, c.content.end + 2), false);
            self.move_to(Pos::new(line, c.all.end - 1), true);
            return;
        }
        let chars: Vec<char> = self.lines[line].chars().collect();
        if chars[first.col..last.col].iter().any(|&c| c == '[' || c == ']') {
            return;
        }
        let col = self.caret.col.max(marker);
        let selected = trimmed(&chars, first.col.max(marker)..last.col.max(marker));
        match Some(selected).filter(|r| !r.is_empty()).or_else(|| word(&chars, marker, col)) {
            Some(r) => {
                let text: String = chars[r.clone()].iter().collect();
                // Between the parens, for the address.
                let at = r.end + 3;
                self.splice(r, &format!("[{text}]()"), at);
            }
            None => self.splice(col..col, "[]()", col + 1),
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

    /// A URL pasted over selected text makes that text a link; whether it did.
    pub(super) fn paste_link(&mut self, text: &str) -> bool {
        let url = text.trim();
        let Some((first, last)) = self.selection() else { return false };
        if !is_url(url) || first.line != last.line {
            return false;
        }
        let line = first.line;
        let kind = model::classify(&self.lines)[line];
        let marker = model::marker_len(&self.lines[line], kind);
        if kind.is_code_block() || first.col < marker {
            return false;
        }
        let chars: Vec<char> = self.lines[line].chars().collect();
        let r = trimmed(&chars, first.col..last.col);
        let selected: String = chars[r.clone()].iter().collect();
        let taken = line_constructs(&self.lines[line], marker)
            .iter()
            .any(|c| matches!(c.kind, ConstructKind::Link | ConstructKind::Code) && c.all.start < r.end && r.start < c.all.end);
        if r.is_empty() || selected.contains(['[', ']']) || is_url(&selected) || taken {
            return false;
        }
        // A paren in the address would end the link early.
        let link = format!("[{selected}]({})", url.replace('(', "%28").replace(')', "%29"));
        let col = r.start + link.chars().count();
        // The selection is on the caret's line, which is what `splice` edits.
        self.splice(r, &link, col);
        true
    }
}
