//! The lines agents changed in a note that you haven't read yet: which ones they are is kept
//! in the index, beside the notes (never in a note's text), so nex can highlight them in the
//! note wherever it is opened, also when it was closed as the agent edited it.
//!
//! The index keeps a [`Mark`] for each: an id of its own, a hash of the line's text, and which
//! of the note's lines with that text it is. So a mark is found again after an edit made outside
//! nex, or dropped when that edit leaves it open which line it was; it never goes to a line of
//! yours. Every save works the marks out anew ([`after_save`]): an agent's adds the lines it
//! added or changed, yours takes away the ones you changed. [`seen`] takes away what you have
//! read, by id: told twice, or late, or after a rename, it never takes another line's mark.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::index::{Index, load_index, lock, store_index};
use super::{Author, notes_dir};

/// A line an agent added or changed that you haven't read yet, as a read of the note tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreshLine {
    /// Its number in the note's text, from 0 (`text.lines()`).
    pub line: usize,
    /// Its text's [`line_hash`].
    pub hash: u64,
    /// What [`seen`] knows it by: another edit of the line by an agent gives another id.
    pub id: u64,
}

/// A fresh line, as the index keeps it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Mark {
    pub(super) id: u64,
    /// Its text's [`line_hash`].
    hash: u64,
    /// It is the `nth` (from 0) of the `of` lines with that text.
    nth: usize,
    of: usize,
}

/// The unread lines of a note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Unread {
    pub(super) marks: Vec<Mark>,
    /// Those a save of yours left without their line. nex saves moments after a change, so a line
    /// cut, or typed over by mistake, can be back in a later save.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    lost: Vec<Lost>,
}

/// A mark whose line you took out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Lost {
    id: u64,
    /// Its text's [`line_hash`].
    hash: u64,
    /// When (unix ms).
    at: u64,
}

/// How long a line you took out can come back with its mark (ms). After that, one with its text is
/// taken to be one you wrote.
const LOST_FOR: u64 = 10 * 60 * 1000;
/// How far ahead (ms) one may have been lost, by clocks that differ a little. Further, the clock was
/// set back since, and how long ago it was can't be told.
const LOST_AHEAD: u64 = 60 * 1000;

impl Unread {
    pub(super) fn is_empty(&self) -> bool {
        self.marks.is_empty() && self.lost.is_empty()
    }

    #[cfg(test)]
    pub(super) fn lost_hashes(&self) -> Vec<u64> {
        self.lost.iter().map(|l| l.hash).collect()
    }

    fn has_any(&self, ids: &[u64]) -> bool {
        self.marks.iter().map(|m| m.id).chain(self.lost.iter().map(|l| l.id)).any(|id| ids.contains(&id))
    }

    /// The marks `ids` were read, or their lines are yours now.
    pub(super) fn forget(&mut self, ids: &[u64]) {
        self.marks.retain(|m| !ids.contains(&m.id));
        self.lost.retain(|l| !ids.contains(&l.id));
    }
}

/// A hash of a line's text, without its line end: the same in every build, since the index
/// keeps it.
pub fn line_hash(line: &str) -> u64 {
    hash(line.trim_end_matches(['\r', '\n']))
}

/// FNV-1a, 64 bits.
fn hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Which text this is, for a change made to it only while it is still the note's
/// (`nex-host note edit --base`).
pub fn version(text: &str) -> String {
    format!("{:016x}", hash(text))
}

/// The first id a save at `now` (unix ms) may give: above every one in `index`, and above those
/// given before, also when they have been read and forgotten since.
pub(super) fn first_id(index: &Index, now: u64) -> u64 {
    let last = index.notes.values().flat_map(|e| &e.unread.marks).map(|m| m.id).max();
    (now << 20).max(last.unwrap_or(0).max(index.last_mark) + 1)
}

/// The most cells the table that matches two texts' lines may have; past it (some 2000 changed
/// lines on each side) equal lines are matched in order instead.
const TABLE_LIMIT: usize = 4_000_000;

/// The unread lines of `new`, which `by` saved over `old` at `now` (unix ms), whose unread ones
/// were `unread`; new marks get ids from `next_id` up.
///
/// Where equal lines leave it open which of them went or stayed, only one that is the agent's
/// either way keeps its mark: with one of two equal neighbours yours and one of them deleted,
/// the one left isn't marked. Of an agent's line put in next to an equal one, the later is
/// taken to be the new one.
pub(super) fn after_save(old: &str, new: &str, unread: &Unread, by: &Author, now: u64, next_id: u64) -> Unread {
    let old_ids = by_line(old, &unread.marks);
    let old = lines_of(old);
    let new = lines_of(new);
    let by_agent = matches!(by, Author::Agent { .. });
    let marked: Vec<bool> = old_ids.iter().map(Option::is_some).collect();
    let mut next = next_id..;
    let mut ids: Vec<Option<u64>> = Vec::with_capacity(new.len());
    for ((from, sure), text) in matched(&old, &new, &marked, by_agent).into_iter().zip(&new) {
        ids.push(match from {
            Some(i) => old_ids[i].filter(|_| sure),
            None if by_agent && !text.trim().is_empty() => next.next(),
            None => None,
        });
    }
    let mut lost: Vec<Lost> = unread.lost.iter().filter(|l| l.at <= now + LOST_AHEAD && now.saturating_sub(l.at) < LOST_FOR).copied().collect();
    if !by_agent {
        let kept: HashSet<u64> = ids.iter().flatten().copied().collect();
        let mine: HashSet<u64> = old.iter().zip(&old_ids).filter(|(_, id)| id.is_none()).map(|(text, _)| line_hash(text)).collect();
        // With an equal line of yours, it couldn't be told which of them comes back.
        lost.retain(|l| !mine.contains(&l.hash));
        let gone = old.iter().zip(&old_ids).filter_map(|(text, id)| Some((text, (*id)?))).filter(|(_, id)| !kept.contains(id));
        lost.extend(gone.map(|(text, id)| Lost { id, hash: line_hash(text), at: now }).filter(|l| !mine.contains(&l.hash)));
        bring_back(&new, &mut ids, &mut lost);
    }
    // Only while all lines with its text are the agent's can one that comes back be told to be so.
    let mine: HashSet<u64> = new.iter().zip(&ids).filter(|(_, id)| id.is_none()).map(|(text, _)| line_hash(text)).collect();
    lost.retain(|l| !mine.contains(&l.hash));
    Unread { marks: marks_of(&new, &ids), lost }
}

/// Your save: a marked line you moved, moved a line of yours over, or put back is still the
/// agent's, and gets its mark from `lost`, which has only those of texts whose lines were all
/// marked. That is certain unless more of them have come than were lost.
fn bring_back(new: &[&str], ids: &mut [Option<u64>], lost: &mut Vec<Lost>) {
    let mut now: HashMap<u64, usize> = HashMap::new();
    for (text, id) in new.iter().zip(ids.iter()) {
        *now.entry(line_hash(text)).or_default() += usize::from(id.is_none());
    }
    let mut back: HashMap<u64, VecDeque<u64>> = HashMap::new();
    for l in lost.iter() {
        back.entry(l.hash).or_default().push_back(l.id);
    }
    back.retain(|hash, ids| now.get(hash).is_some_and(|n| *n <= ids.len()));
    for (id, text) in ids.iter_mut().zip(new).filter(|(id, _)| id.is_none()) {
        *id = back.get_mut(&line_hash(text)).and_then(VecDeque::pop_front);
    }
    lost.retain(|l| !ids.contains(&Some(l.id)));
}

/// `text`'s lines, without their line ends.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines().map(|l| l.trim_end_matches('\r')).collect()
}

/// The marks of the lines of a text that have an id in `ids`.
fn marks_of(lines: &[&str], ids: &[Option<u64>]) -> Vec<Mark> {
    let mut of: HashMap<&str, usize> = HashMap::new();
    let nth: Vec<usize> = lines
        .iter()
        .map(|text| {
            let n = of.entry(text).or_default();
            *n += 1;
            *n - 1
        })
        .collect();
    let marked = (0..lines.len()).filter_map(|i| ids[i].map(|id| (i, id)));
    marked.map(|(i, id)| Mark { id, hash: line_hash(lines[i]), nth: nth[i], of: of[lines[i]] }).collect()
}

/// For each line of `new`, the line of `old` it was, if the save left it alone (those of a
/// longest common subsequence), and whether it is the agent's whichever of those subsequences
/// is taken: equal lines can leave a choice. `marked` are the agent's lines of `old`, and with
/// `by_agent` a line that is new is one too.
fn matched(old: &[&str], new: &[&str], marked: &[bool], by_agent: bool) -> Vec<(Option<usize>, bool)> {
    let mut start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let mut end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    // Lines next to the part that changed can be any equal one in it, so they belong to it.
    let changed: HashSet<&str> = old[start..old.len() - end].iter().chain(&new[start..new.len() - end]).copied().collect();
    while end > 0 && changed.contains(old[old.len() - end]) {
        end -= 1;
    }
    while start > 0 && changed.contains(old[start - 1]) {
        start -= 1;
    }
    let kept = |i: usize| (Some(i), marked[i]);
    let a = &old[start..old.len() - end];
    let b = &new[start..new.len() - end];
    let mut from: Vec<(Option<usize>, bool)> = (0..start).map(kept).collect();
    if a.len().saturating_mul(b.len()) > TABLE_LIMIT {
        from.extend(matched_in_order(a, b, &marked[start..], by_agent).into_iter().map(|(i, sure)| (i.map(|i| start + i), sure)));
    } else {
        from.extend(matched_by_table(a, b, &marked[start..], by_agent).into_iter().map(|(i, sure)| (i.map(|i| start + i), sure)));
    }
    from.extend((old.len() - end..old.len()).map(kept));
    from
}

/// [`matched`] for texts too long for the table: equal lines in order.
fn matched_in_order(a: &[&str], b: &[&str], marked: &[bool], by_agent: bool) -> Vec<(Option<usize>, bool)> {
    let mut unused: HashMap<&str, VecDeque<usize>> = HashMap::new();
    for (i, text) in a.iter().enumerate() {
        unused.entry(text).or_default().push_back(i);
    }
    let mut wanted: HashMap<&str, usize> = HashMap::new();
    for text in b {
        *wanted.entry(text).or_default() += 1;
    }
    // Sure where all of them are the agent's.
    let sure: HashSet<&str> = unused
        .iter()
        .filter(|(text, lines)| {
            let now = wanted.get(*text).copied().unwrap_or(0);
            lines.iter().all(|i| marked[*i]) && (by_agent || now <= lines.len())
        })
        .map(|(text, _)| *text)
        .collect();
    b.iter().map(|text| (unused.get_mut(text).and_then(VecDeque::pop_front), sure.contains(text))).collect()
}

/// [`matched`], exactly.
fn matched_by_table(a: &[&str], b: &[&str], marked: &[bool], by_agent: bool) -> Vec<(Option<usize>, bool)> {
    let width = b.len() + 1;
    let at = |i: usize, j: usize| i * width + j;
    // How long the common subsequence of `a[i..]` and `b[j..]` is, and that of `a[..i]` and `b[..j]`.
    let mut after = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            after[at(i, j)] = if a[i] == b[j] { after[at(i + 1, j + 1)] + 1 } else { after[at(i + 1, j)].max(after[at(i, j + 1)]) };
        }
    }
    let mut before = vec![0u32; (a.len() + 1) * width];
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            before[at(i, j)] = if a[i - 1] == b[j - 1] { before[at(i - 1, j - 1)] + 1 } else { before[at(i - 1, j)].max(before[at(i, j - 1)]) };
        }
    }
    let longest = after[0];
    let mut from: Vec<(Option<usize>, bool)> = vec![(None, true); b.len()];
    for i in 0..=a.len() {
        for j in 0..b.len() {
            // Some longest one has `b[j]` as `a[i]`, or leaves it out.
            let is_it = i < a.len() && a[i] == b[j] && before[at(i, j)] + 1 + after[at(i + 1, j + 1)] == longest;
            let is_new = before[at(i, j)] + after[at(i, j + 1)] == longest;
            from[j].1 &= (!is_it || marked[i]) && (!is_new || by_agent);
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            from[j].0 = Some(i);
            (i, j) = (i + 1, j + 1);
        } else if after[at(i + 1, j)] >= after[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
    from
}

/// `marks` as they are in `text` now, which may have been changed outside nex since: a mark is
/// on the same one of the lines with its text, and dropped when there are more or fewer of them.
/// (An edit outside nex that takes out the agent's line and puts in an equal one of yours can't
/// be told from one that moved it.)
pub(super) fn settled(text: &str, marks: &[Mark]) -> Vec<FreshLine> {
    if marks.is_empty() {
        return Vec::new();
    }
    let mut at: HashMap<u64, Vec<usize>> = HashMap::new();
    for (line, text) in text.lines().enumerate() {
        at.entry(line_hash(text)).or_default().push(line);
    }
    let line_of = |m: &Mark| at.get(&m.hash).filter(|lines| lines.len() == m.of).and_then(|lines| lines.get(m.nth)).copied();
    let mut fresh: Vec<FreshLine> = marks.iter().filter_map(|m| Some(FreshLine { line: line_of(m)?, hash: m.hash, id: m.id })).collect();
    fresh.sort_by_key(|f| f.line);
    fresh
}

/// For each line of `text`, the id of its mark.
fn by_line(text: &str, marks: &[Mark]) -> Vec<Option<u64>> {
    let mut ids = vec![None; text.lines().count()];
    for f in settled(text, marks) {
        ids[f.line] = Some(f.id);
    }
    ids
}

/// You have read the fresh lines `ids` of notes in `dir`: they are fresh no more, whatever
/// their notes' files are called by now. Only the index is written. An id nothing has (read
/// already, or its line was changed) is no error, and neither is a folder without notes.
pub fn seen(dir: &Path, ids: &[u64]) -> io::Result<()> {
    let has_any = |index: &Index| index.notes.values().any(|e| e.unread.has_any(ids));
    // Looked at before locking, which would leave a lock file behind.
    if !notes_dir(dir).is_dir() || !has_any(&load_index(dir)) {
        return Ok(());
    }
    let _lock = lock(dir)?;
    let mut index = load_index(dir);
    if !has_any(&index) {
        return Ok(());
    }
    for entry in index.notes.values_mut() {
        entry.unread.forget(ids);
    }
    store_index(dir, &mut index)
}
