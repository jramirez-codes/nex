//! Listing a folder's notes, reading one, and finding one by name.

use std::io;
use std::path::Path;
use std::time::UNIX_EPOCH;

use super::folders::{MAX_DEPTH, join, split};
use super::fresh::settled;
use super::index::{Entry, load_index};
use super::text::{checkboxes, title_of};
use super::{Note, check_path, notes_dir, outside};

/// How far past the recorded edit a file's mtime may be before it counts as changed outside
/// nex (writing the file and recording the edit are not at the same instant).
pub(super) const SLACK_MS: u64 = 2000;

pub(super) fn mtime_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The note `file` with `text`, as `entry` records it; `mtime` is the file's, to notice an
/// edit made outside nex (none: trust the entry).
pub(super) fn note_of(file: &str, text: &str, entry: Option<&Entry>, mtime: Option<u64>) -> Note {
    let entry = entry.filter(|e| e.is_recorded());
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

/// The most files and folders looked at in folders: a build folder in there is not walked
/// whole on every listing.
const MAX_SEEN: usize = 10_000;

/// Every note in `dir`, the latest edited first: all at the top, and in folders up to
/// [`MAX_IN_FOLDERS`] of them, among [`MAX_SEEN`] files. A folder with no notes folder has none.
pub fn list(dir: &Path) -> io::Result<Vec<Note>> {
    list_up_to(dir, MAX_IN_FOLDERS, MAX_SEEN)
}

/// [`list`], reading at most `max` notes in folders and looking at `max_seen` files and folders
/// there: the shallowest folders first, then by name. Hidden folders, links and `node_modules`
/// are left out; a folder that can't be read has no notes.
pub(super) fn list_up_to(dir: &Path, max: usize, max_seen: usize) -> io::Result<Vec<Note>> {
    let root = notes_dir(dir);
    if !root.exists() {
        return Ok(Vec::new());
    }
    let index = load_index(dir);
    let mut notes = Vec::new();
    let (mut in_folders, mut seen) = (0, 0);
    // The folders `depth` down, in order.
    let mut level = vec![String::new()];
    for depth in 0..=MAX_DEPTH {
        let mut below = Vec::new();
        for folder in &level {
            if depth > 0 && (in_folders >= max || seen >= max_seen) {
                break;
            }
            let items = match std::fs::read_dir(root.join(folder)) {
                Ok(items) => items,
                Err(e) if depth == 0 => return Err(e),
                Err(_) => continue,
            };
            let left = if depth == 0 { usize::MAX } else { max_seen - seen };
            let mut items: Vec<_> =
                items.take(left).filter_map(|item| item.ok()).filter_map(|item| Some((item.file_name().into_string().ok()?, item))).collect();
            if depth > 0 {
                // One for the folder itself, so empty ones count too.
                seen += items.len() + 1;
            }
            items.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, item) in items {
                if name.starts_with('.') {
                    continue;
                }
                let Ok(kind) = item.file_type() else { continue };
                let file = join(folder, &name);
                if kind.is_dir() {
                    // Only folders whose notes can be named (see `check_name`).
                    if depth < MAX_DEPTH && !name.contains("..") && name != "node_modules" {
                        below.push(file);
                    }
                    continue;
                }
                if !kind.is_file() || !name.ends_with(".md") || (depth > 0 && in_folders >= max) {
                    continue;
                }
                let Ok(meta) = item.metadata() else { continue };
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

/// The note whose file is `file`, spelled as on disk; `None` when there is none. Looked at
/// directly, so one past [`list`]'s limits is found too.
pub(super) fn note_at(dir: &Path, file: &str) -> Option<Note> {
    check_path(dir, file).ok().filter(|()| file.ends_with(".md"))?;
    let mut at = notes_dir(dir);
    for part in file.split('/') {
        // The disk may ignore case; the index doesn't.
        if !std::fs::read_dir(&at).ok()?.flatten().any(|item| item.file_name() == part) {
            return None;
        }
        at.push(part);
    }
    let meta = std::fs::symlink_metadata(&at).ok().filter(|m| m.is_file())?;
    let text = std::fs::read_to_string(&at).ok()?;
    Some(note_of(file, &text, load_index(dir).notes.get(file), Some(mtime_ms(&meta))))
}

/// The note `name` names. A name ending in `.md` is its file (`plans/alpha.md`) and nothing
/// else. Any other is that without `.md`, its file's name without its folder (`alpha`), or
/// its title (case ignored), in that order.
pub fn find(dir: &Path, name: &str) -> io::Result<Option<Note>> {
    if name.ends_with(".md") {
        return Ok(note_at(dir, name));
    }
    if let Some(note) = note_at(dir, &format!("{name}.md")) {
        return Ok(Some(note));
    }
    let mut notes = list(dir)?;
    let at = notes
        .iter()
        .position(|n| split(&n.file).1.strip_suffix(".md") == Some(name))
        .or_else(|| notes.iter().position(|n| n.title.eq_ignore_ascii_case(name)));
    Ok(at.map(|i| notes.swap_remove(i)))
}

/// Note `file`'s text, and its metadata with the lines of that text you haven't read
/// ([`Note::fresh`]): exactly that file's, never one of the same name in another folder
/// ([`find`] is for a name someone typed). `NotFound` too when it is renamed or moved away
/// during the read: what is left to say of it then is who started it, wrongly nobody.
///
/// Of the lines changed outside nex since it last read or wrote the note, those in the index
/// are told from then on ([`outside`]): the first read of a note puts it there.
pub fn read_with_note(dir: &Path, file: &str) -> io::Result<(String, Option<Note>)> {
    read_around(dir, file, || {})
}

/// [`read_with_note`], with `between` run after the text is read, for a test to rename it then.
pub(super) fn read_around(dir: &Path, file: &str, between: impl FnOnce()) -> io::Result<(String, Option<Note>)> {
    let mut text = read(dir, file)?;
    between();
    let path = notes_dir(dir).join(file);
    let mut index = load_index(dir);
    if outside::is_news(index.notes.get(file), &text) && path.exists() {
        // Where the index can't be written, it is read all the same.
        if let Ok(Some(taken)) = outside::take_in(dir, file) {
            text = taken;
        }
        index = load_index(dir);
    }
    let mtime = std::fs::metadata(&path).ok().map(|m| mtime_ms(&m));
    let entry = index.notes.get(file);
    // The file goes before its entry does, so with neither it went during this read.
    if entry.is_none() && !path.exists() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("no note {file}")));
    }
    let mut note = note_of(file, &text, entry, mtime);
    if let Some(entry) = entry {
        note.fresh = settled(&text, &entry.unread.marks);
    }
    Ok((text, Some(note)))
}
