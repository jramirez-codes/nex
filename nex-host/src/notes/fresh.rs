//! The lines agents changed in a note that you haven't read yet: which ones they are is kept
//! in the index, beside the notes (never in a note's text), so nex can highlight them in the
//! note wherever it is opened, also when it was closed as the agent edited it.
//!
//! Each is a line's number with a hash of its text ([`FreshLine`]), so one that moved or
//! changed since (an edit made outside nex) is found again or dropped, never put on another
//! line. Every save works them out anew ([`after_save`]): an agent's adds the lines it added or
//! changed, yours takes away the ones you changed. [`seen`] takes away what you have read.

use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::Author;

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

/// The fresh lines of `new`, which `by` saved over `old`, whose fresh lines were `fresh`.
#[allow(dead_code)] // called once saves record them
pub(super) fn after_save(_old: &str, _new: &str, _fresh: &[FreshLine], _by: &Author) -> Vec<FreshLine> {
    Vec::new()
}

/// `fresh` as they are in `text` now, which may have been changed outside nex since.
#[allow(dead_code)] // called once reads answer with them
pub(super) fn settled(_text: &str, _fresh: &[FreshLine]) -> Vec<FreshLine> {
    Vec::new()
}

/// You have read `lines` of note `file`: they are fresh no more. Only the index is written. A
/// line that has changed since stays fresh, and a note that isn't there is no error.
pub fn seen(_dir: &Path, _file: &str, _lines: &[FreshLine]) -> io::Result<()> {
    Ok(())
}
