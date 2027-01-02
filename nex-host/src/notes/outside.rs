//! Changes made to a note's file by anything but nex and nex-host. The index has the lines each
//! note had when nex last wrote or read it ([`Known`]); what differs from them was changed
//! outside, by an agent as far as nex can tell, and is marked as its change
//! ([`fresh`](super::fresh)).

use super::folders::split;
use super::fresh::{Unread, after_change, first_id, line_hash};
use super::index::{Entry, Index, ensure_dir, load_index, lock, store_index};
use super::listing::mtime_ms;
use super::notes_dir;
use super::text::title_of;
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
/// How long it is given between two looks, and how many it gets at most.
const LOOK_AGAIN: Duration = Duration::from_millis(20);
const LOOKS: usize = 10;

/// Whether `text`, in the file of the note with `entry`, has something nex doesn't know of. An
/// emptied file doesn't: it is most likely about to be written, and all of it would be new then.
pub(super) fn is_news(entry: Option<&Entry>, text: &str) -> bool {
    !text.trim().is_empty() && entry.and_then(|e| e.known.as_ref()).is_none_or(|known| *known != Known::of(text))
}

/// Mark what was changed outside nex in note `file`, which holds `text`. Nothing is marked in a
/// note whose lines weren't known: there is nothing to compare them with.
pub(super) fn mark(index: &mut Index, file: &str, text: &str, now: u64) {
    let next_id = first_id(index, now);
    let Some(entry) = index.notes.get_mut(file) else { return };
    let now_known = Known::of(text);
    if let Some(known) = entry.known.as_ref().filter(|known| **known != now_known) {
        entry.unread = after_change(&known.0, text, &entry.unread, true, now, next_id);
        index.last_mark = index.last_mark.max(entry.unread.last_id());
    }
    entry.known = Some(now_known);
}

/// Mark what was changed outside nex in note `file`, and record the note if nothing has yet: the
/// text that was marked, or `None` if there was nothing to mark after all.
pub(super) fn take_in(dir: &Path, file: &str) -> io::Result<Option<String>> {
    ensure_dir(dir)?;
    let _lock = lock(dir)?;
    let path = notes_dir(dir).join(file);
    let text = settled_text(&path)?;
    let mut index = load_index(dir);
    if !is_news(index.notes.get(file), &text) {
        return Ok(None);
    }
    if !index.notes.contains_key(file) {
        // As a listing shows it: started when its file was last written, by nobody known.
        let at = mtime_ms(&std::fs::metadata(&path)?);
        let name = split(file).1;
        let title = title_of(&text).unwrap_or_else(|| name.strip_suffix(".md").unwrap_or(name).to_string());
        let entry =
            Entry { title, started_by: None, started_at: at, edited_by: None, edited_at: at, key: None, unread: Unread::default(), known: None };
        index.notes.insert(file.to_string(), entry);
    }
    mark(&mut index, file, &text, now_ms());
    store_index(dir, &mut index)?;
    Ok(Some(text))
}

/// The text of the file at `path`, once whoever may be writing it is done: with half of it
/// known, the other half would be new.
fn settled_text(path: &Path) -> io::Result<String> {
    let mut text = std::fs::read_to_string(path)?;
    for _ in 0..LOOKS {
        let written = std::fs::metadata(path)?.modified().ok();
        if written.and_then(|at| SystemTime::now().duration_since(at).ok()).is_none_or(|ago| ago > SETTLES) {
            break;
        }
        std::thread::sleep(LOOK_AGAIN);
        let again = std::fs::read_to_string(path)?;
        if again == text {
            break;
        }
        text = again;
    }
    Ok(text)
}
