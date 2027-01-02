//! Changes made to a note's file by anything but nex and nex-host. The index has the lines each
//! note had when nex last wrote or read it ([`Known`]); what differs from them was changed
//! outside, by an agent as far as nex can tell, and is marked as its change
//! ([`fresh`](super::fresh)).

use super::fresh::{after_change, first_id, line_hash};
use super::index::{Index, ensure_dir, lock, store_index, try_load_index};
use super::notes_dir;
use crate::util::now_ms;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// The hashes of a text's lines. The index keeps them as one string, 16 hex digits each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Known(Vec<u64>);

impl Known {
    pub(super) fn of(text: &str) -> Known {
        Known(text.lines().map(line_hash).collect())
    }
}

impl Serialize for Known {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&self.0.iter().map(|hash| format!("{hash:016x}")).collect::<String>())
    }
}

impl<'de> Deserialize<'de> for Known {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Known, D::Error> {
        let text = String::deserialize(from)?;
        // Not an error, which would cost the whole index: what can't be read matches no line.
        let hash = |digits: &[u8]| std::str::from_utf8(digits).ok().and_then(|d| u64::from_str_radix(d, 16).ok()).unwrap_or(0);
        Ok(Known(text.as_bytes().chunks(16).map(hash).collect()))
    }
}

/// A file written this lately may still be being written.
const SETTLES: Duration = Duration::from_millis(200);
/// How long it is given between two looks, and how many it gets at most (a second in all).
const LOOK_AGAIN: Duration = Duration::from_millis(20);
const LOOKS: usize = 50;

/// Whether `text`, in the file of a note whose lines were `known`, has something nex doesn't know
/// of. An emptied file doesn't: it is most likely about to be written, and all of it would be new
/// then.
pub(super) fn is_news(known: Option<&Known>, text: &str) -> bool {
    !text.trim().is_empty() && known.is_none_or(|known| *known != Known::of(text))
}

/// Mark what was changed outside nex in note `file`, which holds `text`. Nothing is marked in a
/// note whose lines weren't known: there is nothing to compare them with.
pub(super) fn mark(index: &mut Index, file: &str, text: &str, now: u64) {
    let next_id = first_id(index, now);
    let (unread, known) = match index.notes.get_mut(file) {
        Some(entry) => (&mut entry.unread, &mut entry.known),
        None => {
            let lines = index.unrecorded.entry(file.to_string()).or_default();
            (&mut lines.unread, &mut lines.known)
        }
    };
    let now_known = Known::of(text);
    if let Some(known) = known.as_ref().filter(|known| **known != now_known) {
        *unread = after_change(&known.0, text, unread, true, now, next_id);
        index.last_mark = index.last_mark.max(unread.last_id());
    }
    *known = Some(now_known);
}

/// Mark what was changed outside nex in note `file`, and know its lines from now on: the text
/// that was marked, or `None` if there was nothing to mark after all, or the file is still being
/// written: with half of it known, the other half would be new. The next read marks it then.
pub(super) fn take_in(dir: &Path, file: &str) -> io::Result<Option<String>> {
    let path = notes_dir(dir).join(file);
    // Waited for without the lock, which others' saves need.
    for _ in 0..LOOKS {
        if is_quiet(&path)? {
            break;
        }
        std::thread::sleep(LOOK_AGAIN);
    }
    ensure_dir(dir)?;
    let _lock = lock(dir)?;
    let text = std::fs::read_to_string(&path)?;
    let mut index = try_load_index(dir)?;
    if !is_quiet(&path)? || !is_news(index.known(file), &text) {
        return Ok(None);
    }
    mark(&mut index, file, &text, now_ms());
    store_index(dir, &mut index)?;
    Ok(Some(text))
}

/// Whether the file at `path` was last written more than [`SETTLES`] ago.
fn is_quiet(path: &Path) -> io::Result<bool> {
    let written = std::fs::metadata(path)?.modified().ok();
    // A time still to come says nothing: another machine's clock.
    Ok(written.and_then(|at| SystemTime::now().duration_since(at).ok()).is_none_or(|ago| ago > SETTLES))
}
