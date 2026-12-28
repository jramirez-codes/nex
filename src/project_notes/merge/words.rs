//! One line changed on both sides, by its words.

use super::diff::{Hunk, common, hunks};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;

/// The least two lines share (of 1) to be one line edited: more than half. Of two short tasks
/// that share a word one was put in for the other, and a tick must not go over to it.
pub const ALIKE: f32 = 0.501;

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
pub fn unmarked(line: &str) -> &str {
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

    /// What it says, if it has words: two lines with the same are the same line.
    pub fn says(&self) -> Option<&str> {
        (!self.words.is_empty()).then_some(self.text)
    }
}

/// What `line` says after its marks, if it has words.
pub fn said(line: &str) -> Option<&str> {
    let text = unmarked(line);
    text.contains(in_word).then_some(text)
}

/// How much two lines say the same, from 0 to 1: by their words. Where one has all of the
/// other's words, or they differ by a word that only goes on (a save can fall in the middle of
/// typing it), at least [`ALIKE`]. List marks, boxes and blanks say nothing.
pub fn share(a: &Content, b: &Content) -> f32 {
    likeness(a, b).0
}

/// The [`share`] of the line `a` and a new one, `b`, and whether one has all of the other's words
/// and little more, or `b` is `a` made much longer: all its words, three or more, in their order.
pub fn likeness(a: &Content, b: &Content) -> (f32, bool) {
    if a.words.is_empty() || b.words.is_empty() {
        return (if a.text == b.text { 1.0 } else { 0.0 }, false);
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
    let holds = both == a.words.len().min(b.words.len());
    if share >= ALIKE {
        return (share, holds);
    }
    let grew = holds || (a.words.len() == b.words.len() && both + 1 == a.words.len() && word_goes_on(a.text, b.text));
    let longer = both == a.words.len() && both >= 3 && in_order(a.text, b.text);
    (if grew { ALIKE } else { share }, longer)
}

/// Whether the words of `a` are all in `b`, in their order.
fn in_order(a: &str, b: &str) -> bool {
    let mut has = split(b).map(str::to_lowercase);
    split(a).map(str::to_lowercase).all(|w| has.any(|h| h == w))
}

/// Whether the word in which these two lines differ is the start of the other's. A number that
/// goes on is another number.
fn word_goes_on(a: &str, b: &str) -> bool {
    let words = |line: &str| split(line).map(str::to_lowercase).collect::<Vec<_>>();
    let (a, b) = (words(a), words(b));
    let other = |of: &[String], than: &[String]| of.iter().find(|w| !than.contains(w)).cloned();
    let (Some(a), Some(b)) = (other(&a, &b), other(&b, &a)) else { return false };
    a.strip_prefix(b.as_str()).or(b.strip_prefix(a.as_str())).is_some_and(|rest| !rest.contains(|c: char| c.is_ascii_digit()))
}

/// Whether `line` has every change that made `was` into `change`: all the pieces of `change`,
/// in their order, and none that it took out. Blanks it changed must be so in `line` too.
pub fn has_change(was: &str, change: &str, line: &str) -> bool {
    let (was, change, line) = (pieces(was), pieces(change), pieces(line));
    let mut rest = line.iter();
    let added = change.iter().filter(|p| !p.trim().is_empty()).all(|p| rest.any(|q| q == p));
    let gone = hunks(&was, &line);
    let is_gone = |i: usize| gone.get(gone.partition_point(|h| h.a.end <= i)).is_some_and(|h| h.a.contains(&i));
    let blank = |run: &[&str]| run.iter().all(|p| p.trim().is_empty());
    added
        && hunks(&was, &change).into_iter().all(|h| {
            if blank(&was[h.a.clone()]) && blank(&change[h.b.clone()]) {
                return gone.iter().any(|g| g.a == h.a && line[g.b.clone()] == change[h.b.clone()]);
            }
            h.a.clone().all(|i| was[i].trim().is_empty() || is_gone(i))
        })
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

/// The most pieces between two changes looked at for something that parts them.
const NEAR: usize = 64;

/// Whether nothing parts the changes `h` of `m` and `g` of `t`, `h` being the first: no blank,
/// nor two characters that are words by themselves (`3月4日` is one thing, a sentence isn't).
fn touch(base: &[&str], (m, h): (&Words, &Hunk), (t, g): (&Words, &Hunk)) -> bool {
    let blank = |p: &&str| p.starts_with(char::is_whitespace);
    let alone = |p: &str| p.starts_with(stands_alone);
    // (Of a very long word only this much is looked at: the safe answer is that they touch.)
    let between = &base[h.a.end..g.a.start];
    let between = &between[..between.len().min(NEAR)];
    // A blank taken out parts them no more where that joined what was around it.
    let far_h = h.b.start.checked_sub(1).and_then(|i| m.pieces.get(i));
    let far_g = t.pieces.get(g.b.end);
    let out_h = base[h.a.clone()].last().filter(|_| h.b.is_empty() && far_h.is_none_or(blank));
    let out_g = base[g.a.clone()].first().filter(|_| g.b.is_empty() && far_g.is_none_or(blank));
    // Nor does one put in for what was joined to the other change (`4:30` made `4 pm`), or in
    // the middle of a word (`4:30` made `4 5:30`).
    let goes_on = |mut rest: Box<dyn Iterator<Item = &&str> + '_>| rest.by_ref().take(NEAR).take_while(|p| !blank(p)).any(|p| p.starts_with(in_word));
    let splits_h = h.a.is_empty() && goes_on(Box::new(base[..h.a.start].iter().rev()));
    let splits_g = g.a.is_empty() && goes_on(Box::new(base[g.a.end..].iter()));
    let in_h = m.pieces[h.b.clone()].last().filter(|_| !splits_h && base[h.a.clone()].last().is_none_or(blank));
    let in_g = t.pieces[g.b.clone()].first().filter(|_| !splits_g && base[g.a.clone()].first().is_none_or(blank));
    let edges = [out_h, in_h, out_g, in_g];
    !edges.into_iter().flatten().chain(between).any(blank) && !between.windows(2).any(|w| alone(w[0]) && alone(w[1]))
}

/// Which changes of `m` touch one of `t`: together they would make a time, an address or a
/// word that nobody wrote. A mark put in or taken out beside a word (`(`, `,`, `**`) is fine,
/// and so is a change both made.
fn touching(base: &[&str], m: &Words, t: &Words) -> Vec<bool> {
    let weighs = |w: &Words, h: &Hunk| {
        let (old, new) = (&base[h.a.clone()], &w.pieces[h.b.clone()]);
        let says = |run: &[&str]| run.iter().any(|p| p.starts_with(in_word));
        let shows = |run: &[&str]| run.iter().any(|p| !p.trim().is_empty());
        says(old) || says(new) || (!old.is_empty() && !new.is_empty() && (shows(old) || shows(new)))
    };
    let shared = |w: &Words, h: &Hunk, of: &Words| {
        let same = of.hunks.get(of.hunks.partition_point(|g| (g.a.start, g.a.end) < (h.a.start, h.a.end)));
        same.is_some_and(|g| g.a == h.a && of.pieces[g.b.clone()] == w.pieces[h.b.clone()])
    };
    let theirs: Vec<&Hunk> = t.hunks.iter().filter(|g| weighs(t, g) && !shared(t, g, m)).collect();
    let touches = |h: &Hunk| {
        let before = &theirs[..theirs.partition_point(|g| g.a.end <= h.a.start)];
        let after = &theirs[theirs.partition_point(|g| g.a.start < h.a.end)..];
        before.iter().rev().find(|g| !meets(&g.a, &h.a)).is_some_and(|g| touch(base, (t, g), (m, h)))
            || after.iter().find(|g| !meets(&g.a, &h.a)).is_some_and(|g| touch(base, (m, h), (t, g)))
    };
    m.hunks.iter().map(|h| weighs(m, h) && !shared(m, h, t) && touches(h)).collect()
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
        if !run.is_empty() {
            self.blank_after = blank(changes.last().and_then(|h| side.pieces.get(h.b.end)));
        }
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
    let touching = touching(&base, &m, &t);
    if touching.contains(&true) {
        if clash == Clash::Both {
            return None;
        }
        let mut touching = touching.into_iter();
        m.hunks.retain(|_| touching.next() != Some(true));
    }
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

/// `theirs`, edited from `was`, with the blanks I put in or took out at its end (`mine` differs
/// from `was` only there): the next word I type goes after them.
pub fn with_end_of(was: &str, mine: &str, theirs: &str) -> String {
    let end = |line: &str| line[line.trim_end().len()..].to_string();
    if end(theirs) == end(was) { format!("{}{}", theirs.trim_end(), end(mine)) } else { theirs.to_string() }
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
