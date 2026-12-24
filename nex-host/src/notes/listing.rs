//! Listing a folder's notes, reading one, and finding one by name.

use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::folders::{MAX_DEPTH, join, split};
use super::fresh::settled;
use super::index::{Entry, load_index};
use super::text::{checkboxes, title_of};
use super::{Note, check_path, notes_dir};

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
    Note { file: file.to_string(), title, started_by, started_at, edited_by, edited_at, checked, boxes, fresh: Vec::new() }
}

/// The most notes read from folders; the ones at the top are all read.
const MAX_IN_FOLDERS: usize = 1000;

/// Every note in `dir`, the latest edited first: all at the top, and in folders up to
/// [`MAX_IN_FOLDERS`] of them. A folder with no notes folder has none.
pub fn list(dir: &Path) -> io::Result<Vec<Note>> {
    list_up_to(dir, MAX_IN_FOLDERS)
}

/// [`list`], reading at most `max` notes in folders: the shallowest folders first, then by
/// name. Hidden folders, links and `node_modules` are left out; a folder that can't be read
/// has no notes.
pub(super) fn list_up_to(dir: &Path, max: usize) -> io::Result<Vec<Note>> {
    let root = notes_dir(dir);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let index = load_index(dir);
    let mut notes = Vec::new();
    let mut in_folders = 0;
    // The folders `depth` down, in order.
    let mut level = vec![String::new()];
    for depth in 0..=MAX_DEPTH {
        let mut below = Vec::new();
        for folder in &level {
            if depth > 0 && in_folders >= max {
                break;
            }
            let items = match std::fs::read_dir(root.join(folder)) {
                Ok(items) => items,
                Err(e) if depth == 0 => return Err(e),
                Err(_) => continue,
            };
            let mut items: Vec<_> =
                items.filter_map(|item| item.ok()).filter_map(|item| Some((item.file_name().into_string().ok()?, item))).collect();
            items.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, item) in items {
                if name.starts_with('.') {
                    continue;
                }
                let Ok(meta) = item.metadata() else { continue };
                let file = join(folder, &name);
                if meta.is_dir() {
                    // Only folders whose notes can be named (see `check_name`).
                    if depth < MAX_DEPTH && !name.contains("..") && name != "node_modules" {
                        below.push(file);
                    }
                    continue;
                }
                if !meta.is_file() || !name.ends_with(".md") || (depth > 0 && in_folders >= max) {
                    continue;
                }
                let Ok(text) = std::fs::read_to_string(item.path()) else { continue };
                notes.push(note_of(&file, &text, index.notes.get(&file), Some(mtime_ms(&meta))));
                in_folders += usize::from(depth > 0);
            }
        }
        level = below;
    }
    notes.sort_by(|a, b| b.edited_at.cmp(&a.edited_at).then_with(|| a.file.cmp(&b.file)));
    Ok(notes)
}

/// The note `file`'s text.
pub fn read(dir: &Path, file: &str) -> io::Result<String> {
    check_path(dir, file)?;
    std::fs::read_to_string(notes_dir(dir).join(file))
}

/// The note `name` names. A name ending in `.md` is its file (`plans/alpha.md`) and nothing
/// else. Any other is that without `.md`, its file's name without its folder (`alpha`), or
/// its title (case ignored), in that order.
pub fn find(dir: &Path, name: &str) -> io::Result<Option<Note>> {
    let mut notes = list(dir)?;
    let at = if name.ends_with(".md") {
        notes.iter().position(|n| n.file == name)
    } else {
        notes
            .iter()
            .position(|n| n.file.strip_suffix(".md") == Some(name))
            .or_else(|| notes.iter().position(|n| split(&n.file).1.strip_suffix(".md") == Some(name)))
            .or_else(|| notes.iter().position(|n| n.title.eq_ignore_ascii_case(name)))
    };
    Ok(at.map(|i| notes.swap_remove(i)))
}

/// Note `file`'s text, and its metadata with the lines of that text you haven't read
/// ([`Note::fresh`]): exactly that file's, never one of the same name in another folder
/// ([`find`] is for a name someone typed).
pub fn read_with_note(dir: &Path, file: &str) -> io::Result<(String, Option<Note>)> {
    let text = read(dir, file)?;
    let mtime = std::fs::metadata(notes_dir(dir).join(file)).ok().map(|m| mtime_ms(&m));
    let index = load_index(dir);
    let entry = index.notes.get(file);
    let mut note = note_of(file, &text, entry, mtime);
    if let Some(entry) = entry {
        note.fresh = settled(&text, &entry.unread.marks);
    }
    Ok((text, Some(note)))
}
