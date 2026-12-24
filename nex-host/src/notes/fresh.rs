//! The lines agents changed in a note that you haven't read yet: which ones they are is kept
//! in the index, beside the notes (never in a note's text), so nex can highlight them in the
//! note wherever it is opened, also when it was closed as the agent edited it.
//!
//! Each is a line's number with a hash of its text ([`FreshLine`]), so one that moved or
//! changed since (an edit made outside nex) is found again or dropped, never put on another
//! line. Every save works them out anew ([`after_save`]): an agent's adds the lines it added or
//! changed, yours takes away the ones you changed. [`seen`] takes away what you have read.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::index::{Index, load_index, lock, store_index};
use super::listing::read;
use super::{Author, check_name, notes_dir};

/// A line an agent added or changed that you haven't read yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FreshLine {
    /// Its number in the note's text, from 0 (`text.lines()`).
    pub line: usize,
    /// Its text's [`line_hash`].
    pub hash: u64,
}

/// A hash of a line's text, without its line end: the same in every build (FNV-1a, 64 bits),
/// since the index keeps it.
pub fn line_hash(line: &str) -> u64 {
    line.trim_end_matches(['\r', '\n']).bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The most cells the table that matches two texts' lines may have; past it (some 2000 changed
/// lines on each side) equal lines are matched in order instead.
const TABLE_LIMIT: usize = 4_000_000;

/// The fresh lines of `new`, which `by` saved over `old`, whose fresh lines were `fresh`.
pub(super) fn after_save(old: &str, new: &str, fresh: &[FreshLine], by: &Author) -> Vec<FreshLine> {
    let marked: BTreeSet<usize> = settled(old, fresh).iter().map(|f| f.line).collect();
    let old: Vec<&str> = old.lines().map(|l| l.trim_end_matches('\r')).collect();
    let new: Vec<&str> = new.lines().map(|l| l.trim_end_matches('\r')).collect();
    let agent = matches!(by, Author::Agent { .. });
    matched(&old, &new)
        .into_iter()
        .zip(&new)
        .enumerate()
        .filter(|(_, (from, text))| match from {
            Some(i) => marked.contains(i),
            None => agent && !text.trim().is_empty(),
        })
        .map(|(line, (_, text))| FreshLine { line, hash: line_hash(text) })
        .collect()
}

/// For each line of `new`, the line of `old` it was, if the save left it alone: those of a
/// longest common subsequence.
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

/// `fresh` as they are in `text` now, which may have been changed outside nex since.
pub(super) fn settled(text: &str, fresh: &[FreshLine]) -> Vec<FreshLine> {
    if fresh.is_empty() {
        return Vec::new();
    }
    // The lines no mark has taken, by their hash.
    let mut free: HashMap<u64, BTreeSet<usize>> = HashMap::new();
    for (line, text) in text.lines().enumerate() {
        free.entry(line_hash(text)).or_default().insert(line);
    }
    let mut marks = fresh.to_vec();
    marks.sort_by_key(|f| f.line);
    let mut settled = Vec::new();
    let mut moved = Vec::new();
    for mark in marks {
        if free.get_mut(&mark.hash).is_some_and(|lines| lines.remove(&mark.line)) {
            settled.push(mark);
        } else {
            moved.push(mark);
        }
    }
    for mark in moved {
        let Some(lines) = free.get_mut(&mark.hash) else { continue };
        if let Some(line) = nearest(lines, mark.line) {
            lines.remove(&line);
            settled.push(FreshLine { line, hash: mark.hash });
        }
    }
    settled.sort_by_key(|f| f.line);
    settled
}

/// The one of `lines` nearest to `line`; of two as near, the earlier.
fn nearest(lines: &BTreeSet<usize>, line: usize) -> Option<usize> {
    let before = lines.range(..=line).next_back().copied();
    let after = lines.range(line..).next().copied();
    before.into_iter().chain(after).min_by_key(|&l| (l.abs_diff(line), l))
}

/// `marks` without those of the lines `read`: for each, the mark with its hash nearest to it.
pub(super) fn without(mut marks: Vec<FreshLine>, read: &[FreshLine]) -> Vec<FreshLine> {
    for line in read {
        let same = (0..marks.len()).filter(|&i| marks[i].hash == line.hash);
        if let Some(i) = same.min_by_key(|&i| (marks[i].line.abs_diff(line.line), marks[i].line)) {
            marks.remove(i);
        }
    }
    marks
}

/// You have read `lines` of note `file`: they are fresh no more. Only the index is written. A
/// line that has changed since stays fresh, and a note that isn't there is no error.
pub fn seen(dir: &Path, file: &str, lines: &[FreshLine]) -> io::Result<()> {
    check_name(file)?;
    // Looked at before locking, which would leave a lock file behind.
    let marked = |index: &Index| index.notes.get(file).is_some_and(|e| !e.fresh.is_empty());
    if !notes_dir(dir).join(file).is_file() || !marked(&load_index(dir)) {
        return Ok(());
    }
    let _lock = lock(dir)?;
    let mut index = load_index(dir);
    let text = match read(dir, file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let Some(entry) = index.notes.get_mut(file) else { return Ok(()) };
    let left = without(settled(&text, &entry.fresh), lines);
    if left == entry.fresh {
        return Ok(());
    }
    entry.fresh = left;
    store_index(dir, &mut index)
}
