//! One line changed on both sides, by its words.

use super::diff::{Hunk, common, hunks};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

/// The least two lines share (of 1) to be one line edited.
pub const ALIKE: f32 = 0.4;

/// The most words of a line looked at to tell which line it was.
const MAX_WORDS: usize = 64;

/// What happens where both sides changed the same words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clash {
    /// Both lines stay, mine first; and an edited line stays though the other side took it out.
    Both,
    /// Theirs is taken: for an undo step from before the last save, which takes nothing of
    /// theirs back.
    Theirs,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `c` is of a script written without spaces between words: each is a word by itself.
fn stands_alone(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}' | '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

/// Whether `a` and `b` are of one word when side by side.
fn joined(a: char, b: char) -> bool {
    in_word(a) && in_word(b) && !stands_alone(a) && !stands_alone(b)
}

const BOXES: [&str; 3] = ["[ ]", "[x]", "[X]"];

/// `line` in pieces: words, runs of blanks, a checkbox, and any other character by itself.
fn pieces(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let run = |ends: fn(char) -> bool| rest.find(ends).unwrap_or(rest.len());
        let len = if BOXES.iter().any(|b| rest.starts_with(b)) {
            3
        } else if in_word(first) && !stands_alone(first) {
            run(|c| !in_word(c) || stands_alone(c))
        } else if first.is_whitespace() {
            run(|c| !c.is_whitespace())
        } else {
            first.len_utf8()
        };
        let (piece, after) = rest.split_at(len);
        out.push(piece);
        rest = after;
    }
    out
}

/// The words of `line`, in order.
pub fn split(line: &str) -> impl Iterator<Item = &str> {
    pieces(line).into_iter().filter(|p| p.starts_with(in_word))
}

/// `line` after its indent, list mark, number, checkbox or heading mark.
fn unmarked(line: &str) -> &str {
    let line = line.trim();
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let after =
        if digits.len() < line.len() && digits.starts_with(['.', ')']) { &digits[1..] } else { line.trim_start_matches(['-', '*', '+', '#', '>']) };
    // A mark has a blank after it, or is all there is.
    let text = if after.is_empty() || after.starts_with(char::is_whitespace) { after.trim_start() } else { line };
    BOXES.iter().find_map(|b| text.strip_prefix(b)).map_or(text, str::trim_start)
}

/// What a line says, to tell which line it was.
pub struct Content<'a> {
    /// Its words, in small letters, as hashes in order of size.
    words: Vec<u64>,
    text: &'a str,
}

impl Content<'_> {
    pub fn of(line: &str) -> Content<'_> {
        let text = unmarked(line);
        let hash = |word: &str| {
            let mut hasher = DefaultHasher::new();
            word.chars().flat_map(char::to_lowercase).for_each(|c| c.hash(&mut hasher));
            hasher.finish()
        };
        let mut words: Vec<u64> = split(text).take(MAX_WORDS).map(hash).collect();
        words.sort_unstable();
        Content { words, text }
    }
}

/// How much two lines say the same, from 0 to 1: by their words, or, where one has all of the
/// other's words or most of its letters (typing goes on in a word), at least [`ALIKE`]. List
/// marks, boxes and blanks say nothing.
pub fn share(a: &Content, b: &Content) -> f32 {
    if a.words.is_empty() || b.words.is_empty() {
        return if a.text == b.text { 1.0 } else { 0.0 };
    }
    let (mut i, mut j, mut both) = (0, 0, 0);
    while i < a.words.len() && j < b.words.len() {
        match a.words[i].cmp(&b.words[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => (i, j, both) = (i + 1, j + 1, both + 1),
        }
    }
    let share = 2.0 * both as f32 / (a.words.len() + b.words.len()) as f32;
    if share >= ALIKE {
        return share;
    }
    let one_word = |c: &Content| c.words.len() == 1;
    let grew = both == a.words.len().min(b.words.len());
    if grew || (one_word(a) && one_word(b) && mostly_same(a.text, b.text)) { ALIKE } else { share }
}

/// Whether more than half of the longer text is at the start or the end of both.
fn mostly_same(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = common(a.iter(), b.iter());
    let end = common(a[start..].iter().rev(), b[start..].iter().rev());
    2 * (start + end) > a.len().max(b.len())
}

/// Whether `line` has all the pieces of `of`, in their order.
pub fn has_pieces(line: &str, of: &str) -> bool {
    let mut line = pieces(line).into_iter();
    pieces(of).into_iter().filter(|p| !p.trim().is_empty()).all(|p| line.any(|q| q == p))
}

/// One side of a line, its changes taken in order.
struct Words<'a> {
    pieces: Vec<&'a str>,
    hunks: Vec<Hunk>,
    next: usize,
}

impl<'a> Words<'a> {
    fn of(base: &[&'a str], line: &'a str) -> Words<'a> {
        let pieces = pieces(line);
        let hunks = hunks(base, &pieces);
        Words { pieces, hunks, next: 0 }
    }

    fn peek(&self) -> Option<&Hunk> {
        self.hunks.get(self.next)
    }

    /// Take the next change when it is of some of `run`'s pieces too, growing `run` by it.
    fn join(&mut self, run: &mut Range<usize>) -> bool {
        let Some(hunk) = self.peek().filter(|h| meets(&h.a, run)) else { return false };
        *run = run.start.min(hunk.a.start)..run.end.max(hunk.a.end);
        self.next += 1;
        true
    }

    /// `run` of the base as this side has it, its changes there being those since `from`.
    fn side_of(&self, base: &[&'a str], run: &Range<usize>, from: usize) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut at = run.start;
        for hunk in &self.hunks[from..self.next] {
            out.extend(&base[at..hunk.a.start]);
            out.extend(&self.pieces[hunk.b.clone()]);
            at = hunk.a.end;
        }
        out.extend(&base[at..run.end]);
        out
    }
}

/// Whether two changes are of the same place. One that only begins where the other ends isn't.
fn meets(a: &Range<usize>, b: &Range<usize>) -> bool {
    a == b || (a.start < b.end && b.start < a.end)
}

/// A line put together from two sides.
struct Woven {
    text: String,
    /// The change last put in has a blank after it in its own line.
    blank_after: bool,
    /// The pieces of the base it was of.
    last: Range<usize>,
}

impl Woven {
    fn base(&mut self, run: &[&str]) {
        self.put(&run.concat(), false);
    }

    /// The changes of `side` since `from`, of the pieces `of` of the base, which are `run` there.
    fn change(&mut self, side: &Words, from: usize, of: &Range<usize>, run: &[&str]) {
        let blank = |piece: Option<&&str>| piece.is_some_and(|p| p.starts_with(char::is_whitespace));
        let changes = &side.hunks[from..side.next];
        let before = changes.first().and_then(|h| h.b.start.checked_sub(1)).and_then(|i| side.pieces.get(i));
        // Right after the other side's change, a blank beside this one can be what that took
        // out, and the other way round. Two put in at one place are kept apart.
        let next = self.last.end == of.start;
        let took = next && !self.last.is_empty();
        self.blank_after &= next && (!of.is_empty() || self.last == *of);
        self.put(&run.concat(), took && blank(before));
        self.last = of.clone();
        self.blank_after = !run.is_empty() && blank(changes.last().and_then(|h| side.pieces.get(h.b.end)));
    }

    /// Put `run` at the end. Where it had a blank before it, or what it now follows had one
    /// after it, and the other side took that out, there is one again; and never are two words
    /// made one.
    fn put(&mut self, run: &str, blank_before: bool) {
        if let (Some(a), Some(b)) = (self.text.chars().next_back(), run.chars().next())
            && !a.is_whitespace()
            && !b.is_whitespace()
            && (blank_before || self.blank_after || joined(a, b))
        {
            self.text.push(' ');
        }
        self.text.push_str(run);
        self.blank_after &= run.is_empty();
    }
}

/// `mine` and `theirs`, both edited from `base`, as one line; `None` when they changed the same
/// words and `clash` keeps both.
pub fn weave(base: &str, mine: &str, theirs: &str, clash: Clash) -> Option<String> {
    if mine == theirs {
        return Some(mine.to_string());
    }
    let base = pieces(base);
    let (mut m, mut t) = (Words::of(&base, mine), Words::of(&base, theirs));
    let mut out = Woven { text: String::new(), blank_after: false, last: 0..0 };
    let mut at = 0;
    while let Some(mut run) = [m.peek(), t.peek()].into_iter().flatten().map(|h| h.a.clone()).min_by_key(|a| (a.start, a.end)) {
        let (from_m, from_t) = (m.next, t.next);
        while m.join(&mut run) || t.join(&mut run) {}
        out.base(&base[at..run.start]);
        at = run.end;
        let (ours, other) = (m.side_of(&base, &run, from_m), t.side_of(&base, &run, from_t));
        if t.next == from_t {
            out.change(&m, from_m, &run, &ours);
        } else if m.next == from_m || ours == other {
            out.change(&t, from_t, &run, &other);
        } else if clash == Clash::Both {
            return None;
        } else {
            // Words both only put in took the place of nothing: neither is lost.
            if run.is_empty() {
                out.change(&m, from_m, &run, &ours);
            }
            out.change(&t, from_t, &run, &other);
        }
    }
    out.base(&base[at..]);
    Some(out.text)
}

/// Where column `col` (in chars) of the line `from` is once that is the line `to`: after the
/// same character as before.
pub fn col_in(from: &str, to: &str, col: usize) -> usize {
    if from == to || col == 0 {
        return col;
    }
    let (a, b) = (pieces(from), pieces(to));
    let chars = |pieces: &[&str]| pieces.iter().map(|p| p.chars().count()).sum::<usize>();
    // The piece the column is in, or at the end of.
    let (mut piece, mut start) = (0, 0);
    while piece < a.len() && start + a[piece].chars().count() < col {
        start += a[piece].chars().count();
        piece += 1;
    }
    let mut same = (0, 0);
    for hunk in hunks(&a, &b) {
        if hunk.a.start > piece {
            break;
        }
        if hunk.a.contains(&piece) {
            let (old, new) = (a[hunk.a.clone()].concat(), b[hunk.b.clone()].concat());
            let into = col - chars(&a[..hunk.a.start]);
            return chars(&b[..hunk.b.start]) + col_in_changed(&old, &new, into);
        }
        same = (hunk.a.end, hunk.b.end);
    }
    let kept = piece - same.0 + same.1;
    chars(&b[..kept.min(b.len())]) + (col - start)
}

/// [`col_in`] of text that was replaced: by the start and the end the two have in common.
fn col_in_changed(old: &str, new: &str, col: usize) -> usize {
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let start = common(old.iter(), new.iter());
    let end = common(old[start..].iter().rev(), new[start..].iter().rev());
    if col <= start {
        col
    } else if col > old.len() - end {
        new.len() - (old.len() - col)
    } else {
        col.min(new.len() - end)
    }
}
