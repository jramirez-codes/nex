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

/// A hash of a line's text, without its line end: the same in every build (FNV-1a, 64 bits),
/// since the index keeps it.
pub fn line_hash(line: &str) -> u64 {
    line.trim_end_matches(['\r', '\n']).bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The first id a save at `now` (unix ms) may give: above every one in `index`, and above those
/// given before, also when they have been read and forgotten since.
pub(super) fn first_id(index: &Index, now: u64) -> u64 {
    let last = index.notes.values().flat_map(|e| &e.unread).map(|m| m.id).max();
    (now << 20).max(last.map_or(0, |id| id + 1))
}

/// The most cells the table that matches two texts' lines may have; past it (some 2000 changed
/// lines on each side) equal lines are matched in order instead.
const TABLE_LIMIT: usize = 4_000_000;

/// The marks of `new`, which `by` saved over `old`, whose marks were `marks`; new ones get ids
/// from `next_id` up.
///
/// Where equal lines leave it open which of them went or stayed, there are never more marks
/// than are certain: with one of two equal neighbours yours and one of them deleted, the one
/// left isn't marked.
pub(super) fn after_save(old: &str, new: &str, marks: &[Mark], by: &Author, next_id: u64) -> Vec<Mark> {
    let old_ids = by_line(old, marks);
    let old = lines_of(old);
    let new = lines_of(new);
    // Matching from the start and from the end differ just where equal lines leave a choice.
    let forward = matched(&old, &new);
    let mut backward = matched(&reversed(&old), &reversed(&new));
    backward.reverse();
    let backward: Vec<Option<usize>> = backward.into_iter().map(|from| from.map(|i| old.len() - 1 - i)).collect();
    let marked = |from: &[Option<usize>]| {
        let mut n: HashMap<&str, usize> = HashMap::new();
        for (from, text) in from.iter().zip(&new) {
            *n.entry(text).or_default() += usize::from(from.is_some_and(|i| old_ids[i].is_some()));
        }
        n
    };
    let (ahead, behind) = (marked(&forward), marked(&backward));
    let from: Vec<Option<usize>> = (0..new.len()).map(|j| if behind[new[j]] < ahead[new[j]] { backward[j] } else { forward[j] }).collect();
    let mut ids: Vec<Option<u64>> = from.iter().map(|from| from.and_then(|i| old_ids[i])).collect();
    if matches!(by, Author::Agent { .. }) {
        let mut next = next_id..;
        for ((id, from), text) in ids.iter_mut().zip(&from).zip(&new) {
            if from.is_none() && !text.trim().is_empty() {
                *id = next.next();
            }
        }
    } else {
        keep_moved(&old, &old_ids, &new, &from, &mut ids);
    }
    marks_of(&new, &ids)
}

/// Your save: a marked line you moved, or moved a line of yours over, is still the agent's. For
/// each text whose lines are all there still, or were all marked, the marks no line got go to
/// the lines that came from nowhere.
fn keep_moved(old: &[&str], old_ids: &[Option<u64>], new: &[&str], from: &[Option<usize>], ids: &mut [Option<u64>]) {
    let kept: HashSet<u64> = ids.iter().flatten().copied().collect();
    let mut lost: HashMap<&str, VecDeque<u64>> = HashMap::new();
    for (text, id) in old.iter().zip(old_ids) {
        if let Some(id) = id.filter(|id| !kept.contains(id)) {
            lost.entry(text).or_default().push_back(id);
        }
    }
    if lost.is_empty() {
        return;
    }
    lost.retain(|text, _| {
        let was = old.iter().zip(old_ids).filter(|(t, _)| *t == text);
        let all_marked = was.clone().all(|(_, id)| id.is_some());
        all_marked || was.count() == new.iter().filter(|t| *t == text).count()
    });
    for ((id, from), text) in ids.iter_mut().zip(from).zip(new) {
        if from.is_none() {
            *id = lost.get_mut(text).and_then(VecDeque::pop_front);
        }
    }
}

/// `text`'s lines, without their line ends.
fn lines_of(text: &str) -> Vec<&str> {
    text.lines().map(|l| l.trim_end_matches('\r')).collect()
}

fn reversed<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    lines.iter().rev().copied().collect()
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

/// For each line of `new`, the line of `old` it was, if the save left it alone: those of a
/// longest common subsequence, the first ones where there is a choice.
fn matched(old: &[&str], new: &[&str]) -> Vec<Option<usize>> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old[start..].iter().rev().zip(new[start..].iter().rev()).take_while(|(a, b)| a == b).count();
    let mut from = vec![None; new.len()];
    for (j, slot) in from.iter_mut().enumerate().take(start) {
        *slot = Some(j);
    }
    for k in 1..=end {
        from[new.len() - k] = Some(old.len() - k);
    }
    let a = &old[start..old.len() - end];
    let b = &new[start..new.len() - end];
    let middle = &mut from[start..new.len() - end];
    if a.len().saturating_mul(b.len()) > TABLE_LIMIT {
        let mut unused: HashMap<&str, VecDeque<usize>> = HashMap::new();
        for (i, text) in a.iter().enumerate() {
            unused.entry(text).or_default().push_back(start + i);
        }
        for (slot, text) in middle.iter_mut().zip(b) {
            *slot = unused.get_mut(text).and_then(VecDeque::pop_front);
        }
        return from;
    }
    // `table[i * width + j]`: how long the common subsequence of `a[i..]` and `b[j..]` is.
    let width = b.len() + 1;
    let mut table = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i * width + j] =
                if a[i] == b[j] { table[(i + 1) * width + j + 1] + 1 } else { table[(i + 1) * width + j].max(table[i * width + j + 1]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            middle[j] = Some(start + i);
            (i, j) = (i + 1, j + 1);
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    from
}

/// `marks` as they are in `text` now, which may have been changed outside nex since: a mark is
/// on the same one of the lines with its text, and dropped when there are more or fewer of them.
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
    let has_any = |index: &Index| index.notes.values().flat_map(|e| &e.unread).any(|m| ids.contains(&m.id));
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
        entry.unread.retain(|m| !ids.contains(&m.id));
    }
    store_index(dir, &mut index)
}
