//! Saving a note's text, renaming its file when its title changes.

use std::io;
use std::path::Path;

use super::folders::{join, split};
use super::fresh::{after_save, first_id};
use super::index::{Entry, ensure_dir, load_index, lock, stage_index, tmp_name};
use super::listing::{mtime_ms, note_of};
use super::making::write_new;
use super::outside::{self, Known};
use super::text::{slug, title_of};
use super::{Author, Note, check_path, notes_dir};

/// Whether `stem` is `slug`'s file stem: the slug itself, or with a `-N` after it.
pub(super) fn is_stem_of(stem: &str, slug: &str) -> bool {
    stem == slug || stem.strip_prefix(slug).and_then(|r| r.strip_prefix('-')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `file` with its `-N` suffix removed: the stem a heading-less note's title falls back to.
pub(super) fn base_stem(file: &str) -> String {
    let stem = file.strip_suffix(".md").unwrap_or(file);
    match stem.rsplit_once('-') {
        Some((left, n)) if !left.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => left.to_string(),
        _ => stem.to_string(),
    }
}

/// Write `text` as note `file`'s text, edited by `by` at `now`. When its title's slug is no
/// longer the file's, the file is renamed to the new slug (made unique as in [`create`](super::create);
/// never over another note). Returns the note, under its file name now.
pub fn save(dir: &Path, file: &str, text: &str, by: &Author, now: u64) -> io::Result<Note> {
    match save_checked(dir, file, None, text, by, now)? {
        Saved::Written(note) | Saved::Changed { note, .. } => Ok(note),
    }
}

/// What `save` and `save_over` share: under the folder's lock, write `text` as `file`'s text
/// (when `base` is given, only while the file still holds it).
fn save_checked(dir: &Path, file: &str, base: Option<&str>, text: &str, by: &Author, now: u64) -> io::Result<Saved> {
    check_path(dir, file)?;
    let folder = notes_dir(dir);
    let path = folder.join(file);
    if !folder.is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("no note {file}")));
    }
    ensure_dir(dir)?;
    let lock = lock(dir)?;
    let now = now.saturating_add(lock.waited);
    let current = std::fs::read_to_string(&path)
        .map_err(|e| if e.kind() == io::ErrorKind::NotFound { io::Error::new(io::ErrorKind::NotFound, format!("no note {file}")) } else { e })?;
    let mut index = load_index(dir);
    let old = index.notes.get(file).cloned();
    // A note nothing recorded yet was started when its file was last written, by nobody
    // known: as `list` shows it, so [`find_moved`] still finds it after this save renames it.
    let first_seen = std::fs::metadata(&path).ok().map_or(now, |m| mtime_ms(&m));
    if base.is_some_and(|b| b != current) {
        let mtime = std::fs::metadata(&path).ok().map(|m| mtime_ms(&m));
        let note = note_of(file, &current, old.as_ref(), mtime);
        return Ok(Saved::Changed { text: current, note });
    }
    // What was changed outside nex before this save isn't `by`'s.
    outside::mark(&mut index, file, &current, now);
    let unread = index.unread(file).cloned().unwrap_or_default();
    let (inside, name) = split(file);
    let title = title_of(text).or_else(|| old.as_ref().map(|e| e.title.clone())).unwrap_or_else(|| base_stem(name));
    let stem = name.strip_suffix(".md").unwrap_or(name);
    // The text goes to a file of its own first, and in place of the old one only once the index is
    // written too: with an index that didn't hear of it, it would be taken for a change made
    // outside nex.
    let keeps_name = is_stem_of(stem, &slug(&title));
    let (new_file, written) = if keeps_name {
        let tmp = folder.join(join(inside, &tmp_name(name)));
        std::fs::write(&tmp, text).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        (file.to_string(), tmp)
    } else {
        let name = write_new(dir, &index, inside, &slug(&title), text)?;
        let written = folder.join(&name);
        (name, written)
    };
    let entry = Entry {
        title,
        started_by: old.as_ref().and_then(|e| e.started_by.clone()),
        started_at: old.as_ref().map_or(first_seen, |e| e.started_at),
        edited_by: Some(by.clone()),
        edited_at: now,
        key: old.as_ref().and_then(|e| e.key.clone()),
        unread: after_save(&current, text, &unread, by, now, first_id(&index, now)),
        known: Some(Known::of(text)),
    };
    index.last_mark = index.last_mark.max(entry.unread.last_id());
    index.forget(file);
    let note = note_of(&new_file, text, Some(&entry), None);
    index.record(new_file, entry);
    let staged = stage_index(dir, &mut index).and_then(|staged| {
        if keeps_name { std::fs::rename(&written, &path) } else { std::fs::remove_file(&path) }?;
        Ok(staged)
    });
    staged
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&written);
        })?
        .put()?;
    Ok(Saved::Written(note))
}

/// What [`save_over`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Saved {
    /// Written: the note, under its file name now.
    Written(Note),
    /// Not written: the file's text is no longer `base` (it changed outside this writer
    /// since `base` was read). Its text and note as they are now.
    Changed { text: String, note: Note },
}

/// [`save`], but only while the file still holds `base` (the text the caller last read or
/// wrote), checked and written under the folder's lock, so an edit made meanwhile (an
/// agent's `nex-host note edit`) is never overwritten. A missing file is `NotFound`.
pub fn save_over(dir: &Path, file: &str, base: &str, text: &str, by: &Author, now: u64) -> io::Result<Saved> {
    save_checked(dir, file, Some(base), text, by, now)
}
