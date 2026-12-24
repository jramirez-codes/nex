//! Folders inside the notes folder: a note's `file` is its path there, with `/` between
//! (`plans/q1/alpha.md`), and a note's folder is that path without its last part (`plans/q1`,
//! empty at the top). A folder is just a directory: it is made when a note is moved into it and
//! removed when its last note leaves, and nothing else records it.

use std::io;
use std::path::Path;

use super::deleting::{Identity, locate};
use super::index::{Index, ensure_dir, load_index, lock, store_index};
use super::listing::list;
use super::making::{write_named, write_new};
use super::saving::is_stem_of;
use super::text::slug;
use super::{Note, check_path, notes_dir};

/// How many folders deep a note can be: deeper ones aren't listed, nor made.
pub const MAX_DEPTH: usize = 8;

/// A note's `file` as its folder (empty at the top) and its name there:
/// `plans/q1/alpha.md` is `("plans/q1", "alpha.md")`.
pub fn split(file: &str) -> (&str, &str) {
    file.rsplit_once('/').unwrap_or(("", file))
}

/// `name` in `folder` (empty: the top), as a note's `file`: the opposite of [`split`].
pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() { name.to_string() } else { format!("{folder}/{name}") }
}

/// `typed` as a folder's path: the spaces around each part and empty parts dropped
/// (`" Plans / Q1/"` is `Plans/Q1`; nothing left is the top). A name that can't be a folder's
/// is `InvalidInput`, saying why.
pub fn clean_folder(typed: &str) -> io::Result<String> {
    let bad = |why: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, why.to_string()));
    let parts: Vec<&str> = typed.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() > MAX_DEPTH {
        return bad(&format!("Folders can be at most {MAX_DEPTH} deep"));
    }
    for part in &parts {
        if part.starts_with('.') {
            return bad("A folder's name can't start with a dot");
        }
        // Not listed, so a note moved there would be gone from nex.
        if part.eq_ignore_ascii_case("node_modules") {
            return bad("Notes in a folder called node_modules aren't shown");
        }
        if part.contains("..") || part.contains('\\') || part.chars().any(char::is_control) {
            return bad("A folder's name can't contain \"..\", a backslash or a control character");
        }
        if cfg!(windows) && (part.contains(['<', '>', ':', '"', '|', '?', '*']) || part.ends_with('.')) {
            return bad("Windows doesn't allow that name for a folder");
        }
    }
    Ok(parts.join("/"))
}

/// `folder` with each part as the folder already there is spelled, when only the case differs
/// (`plans` is `Plans` if that exists), so no two folders differ only by case. A part that is
/// there but isn't a folder (a file, a link) is `InvalidInput`.
fn as_on_disk(dir: &Path, folder: &str) -> io::Result<String> {
    let mut at = notes_dir(dir);
    let mut found = String::new();
    for part in folder.split('/').filter(|p| !p.is_empty()) {
        let mut names: Vec<String> = Vec::new();
        for item in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            if item.file_type().is_ok_and(|t| t.is_dir()) {
                names.extend(item.file_name().into_string());
            }
        }
        names.sort();
        let lower = part.to_lowercase();
        let name = names.iter().find(|n| *n == part).or_else(|| names.iter().find(|n| n.to_lowercase() == lower));
        let name = name.cloned().unwrap_or_else(|| part.to_string());
        at.push(&name);
        if std::fs::symlink_metadata(&at).is_ok_and(|m| !m.is_dir()) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{name} isn't a folder")));
        }
        found = join(&found, &name);
    }
    Ok(found)
}

/// Remove `folder` and the folders it is in while they are empty, never the notes folder
/// itself nor one that holds anything. One that isn't there is passed over.
pub(super) fn tidy(dir: &Path, folder: &str) {
    let mut left = folder;
    while !left.is_empty() {
        match std::fs::remove_dir(notes_dir(dir).join(left)) {
            // A name too long to make isn't there either.
            Err(e) if !matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidFilename) => break,
            _ => left = split(left).0,
        }
    }
}

/// Take a free name for `note` in `to`: its own, else the next with `-N` after its title's
/// slug when the name is that, after the whole name when not. An empty file holds it, for the
/// note's file to be renamed over.
fn take_name(dir: &Path, index: &Index, to: &str, note: &Note) -> io::Result<String> {
    let name = split(&note.file).1;
    let own = join(to, name);
    if write_named(dir, index, &own, "")? {
        return Ok(own);
    }
    let (stem, titled) = (name.strip_suffix(".md").unwrap_or(name), slug(&note.title));
    let stem = if is_stem_of(stem, &titled) { &titled } else { stem };
    write_new(dir, index, to, stem, "")
}

/// Move the note `identity` of `dir`, last seen as `file`, into `folder` (as typed, see
/// [`clean_folder`]; empty: the top), made if it isn't there: under the folder's lock, wherever
/// the note is now (as [`delete_if`](super::delete_if) finds it). Its text, author and dates
/// stay. It keeps its name unless another note there has it, and never overwrites one. Returns
/// the note, under its file name now; one already in `folder` is left as it is. A folder left
/// empty is removed.
pub fn move_if(dir: &Path, file: &str, identity: &Identity, folder: &str) -> io::Result<Note> {
    check_path(dir, file)?;
    let folder = clean_folder(folder)?;
    if !notes_dir(dir).is_dir() {
        return Err(io::Error::new(io::ErrorKind::NotFound, format!("no note {file}")));
    }
    ensure_dir(dir)?;
    let _lock = lock(dir)?;
    let note = locate(file, identity, list(dir)?)?;
    let from = split(&note.file).0;
    let to = as_on_disk(dir, &folder)?;
    if from == to {
        return Ok(note);
    }
    let moved = put_in(dir, &note, &to);
    // The folder it left, or, when it couldn't be moved, one just made for it.
    tidy(dir, if moved.is_ok() { from } else { &to });
    moved
}

/// [`move_if`]'s move itself: `note`'s file and index entry into folder `to`, or neither.
fn put_in(dir: &Path, note: &Note, to: &str) -> io::Result<Note> {
    let root = notes_dir(dir);
    std::fs::create_dir_all(root.join(to))?;
    let mut index = load_index(dir);
    let file = take_name(dir, &index, to, note)?;
    let (old, new) = (root.join(&note.file), root.join(&file));
    std::fs::rename(&old, &new).inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })?;
    if let Some(entry) = index.notes.remove(&note.file) {
        index.notes.insert(file.clone(), entry);
        // Without its entry the note would lose who started it: back where it was.
        store_index(dir, &mut index).inspect_err(|_| {
            let _ = std::fs::rename(&new, &old);
        })?;
    }
    Ok(Note { file, ..note.clone() })
}
