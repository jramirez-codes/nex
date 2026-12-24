//! Listing a folder's notes, reading one, and finding one by name.

use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::folders::{MAX_DEPTH, join, split};
use super::index::{Entry, Index, load_index};
use super::text::{checkboxes, title_of};
use super::{Note, check_name, notes_dir};

/// How far past the recorded edit a file's mtime may be before it counts as changed outside
/// nex (writing the file and recording the edit are not at the same instant).
pub(super) const SLACK_MS: u64 = 2000;

pub(super) fn mtime_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The note `file` with `text`, as `entry` records it; `mtime` is the file's, to notice an
/// edit made outside nex (none: trust the entry).
pub(super) fn note_of(file: &str, text: &str, entry: Option<&Entry>, mtime: Option<u64>) -> Note {
    let (checked, boxes) = checkboxes(text);
    let name = split(file).1;
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let fallback = mtime.unwrap_or(0);
    let title = title_of(text).or_else(|| entry.map(|e| e.title.clone())).unwrap_or_else(|| stem.to_string());
    let (started_by, started_at, edited_by, edited_at) = match entry {
        Some(e) if mtime.is_none_or(|m| m <= e.edited_at + SLACK_MS) => (e.started_by.clone(), e.started_at, e.edited_by.clone(), e.edited_at),
        Some(e) => (e.started_by.clone(), e.started_at, None, fallback),
        None => (None, fallback, None, fallback),
    };
    Note { file: file.to_string(), title, started_by, started_at, edited_by, edited_at, checked, boxes }
}

/// Add the notes in `folder` of the notes folder `root` (`depth` folders down) to `notes`, and
/// those in its folders. Hidden folders and links are left out; a folder in it that can't be
/// read has no notes.
fn list_in(root: &Path, folder: &str, depth: usize, index: &Index, notes: &mut Vec<Note>) -> io::Result<()> {
    for item in std::fs::read_dir(root.join(folder))? {
        let Ok(item) = item else { continue };
        let Ok(name) = item.file_name().into_string() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        let file = join(folder, &name);
        if meta.is_dir() {
            // Only folders whose notes can be named (see `check_name`).
            if depth < MAX_DEPTH && !name.contains("..") {
                let _ = list_in(root, &file, depth + 1, index, notes);
            }
            continue;
        }
        if !meta.is_file() || !name.ends_with(".md") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(item.path()) else { continue };
        notes.push(note_of(&file, &text, index.notes.get(&file), Some(mtime_ms(&meta))));
    }
    Ok(())
}

/// Every note in `dir`, in any folder, the latest edited first. A folder with no notes folder
/// has none.
pub fn list(dir: &Path) -> io::Result<Vec<Note>> {
    let folder = notes_dir(dir);
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let mut notes = Vec::new();
    list_in(&folder, "", 0, &load_index(dir), &mut notes)?;
    notes.sort_by(|a, b| b.edited_at.cmp(&a.edited_at).then_with(|| a.file.cmp(&b.file)));
    Ok(notes)
}

/// The note `file`'s text.
pub fn read(dir: &Path, file: &str) -> io::Result<String> {
    check_name(file)?;
    std::fs::read_to_string(notes_dir(dir).join(file))
}

/// The note whose file is exactly `file`, never one of the same name in another folder: for a
/// caller that has the file ([`find`] is for a name someone typed). `None` when it isn't there.
pub fn get(dir: &Path, file: &str) -> io::Result<Option<Note>> {
    let text = match read(dir, file) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mtime = std::fs::metadata(notes_dir(dir).join(file)).ok().map(|m| mtime_ms(&m));
    Ok(Some(note_of(file, &text, load_index(dir).notes.get(file), mtime)))
}

/// The note `name` names: its file (`plans/alpha.md`), that without `.md`, its file's name
/// without its folder (`alpha.md`, `alpha`), or its title (case ignored), in that order.
pub fn find(dir: &Path, name: &str) -> io::Result<Option<Note>> {
    let mut notes = list(dir)?;
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let at = notes
        .iter()
        .position(|n| n.file == name)
        .or_else(|| notes.iter().position(|n| n.file.strip_suffix(".md") == Some(stem)))
        .or_else(|| notes.iter().position(|n| split(&n.file).1.strip_suffix(".md") == Some(stem)))
        .or_else(|| notes.iter().position(|n| n.title.eq_ignore_ascii_case(name)));
    Ok(at.map(|i| notes.swap_remove(i)))
}
