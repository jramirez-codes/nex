//! Project notes: markdown notes nex makes for one folder (the folder an agent works in), kept
//! as plain `.md` files in `<dir>/.nex/notes/`, one per note, named by a slug of the note's
//! title. Only files in that folder are notes; markdown elsewhere in the project never is.
//!
//! A note's title is its text's first `# ` heading. Who started it and who last edited it
//! (`you`, or an agent by name), and when, are kept out of the text, in a sidecar
//! (`<dir>/.nex/notes/index.json`), so the `.md` file stays clean markdown. A file changed on
//! disk outside nex (its mtime newer than the recorded edit) reads as edited at that time by
//! nobody in particular. A missing or unreadable index is no error: the notes are still
//! listed, with what the files themselves say.
//!
//! nex (the Agents pane and the note pane) and `nex-host note` (agents, from the command
//! line) both go through here. Times are unix milliseconds ([`crate::util::now_ms`]).

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

/// Where a folder's notes are, under the folder.
pub const DIR: &str = ".nex/notes";
/// The sidecar with the notes' metadata, in [`DIR`].
pub const INDEX: &str = "index.json";

/// The notes folder's own ignore file, so nex's bookkeeping stays out of the notes' repo.
pub const GITIGNORE: &str = ".gitignore";
/// The title of a note made with none.
pub const UNTITLED: &str = "Untitled";

/// Who started or edited a note.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Author {
    /// The person at nex (or at a shell, outside any agent).
    You,
    /// An agent, by its name (`builder`), with its CLI's kind (`claude`, `codex`) when known.
    Agent {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cli: Option<String>,
    },
}

impl Author {
    /// How it's shown: `You`, or the agent's name.
    pub fn label(&self) -> &str {
        match self {
            Author::You => "You",
            Author::Agent { name, .. } => name,
        }
    }
}

/// One note, as listed. Also what the daemon sends of one (`proto::Request::NoteList`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Its file's name in [`DIR`]: `release-checklist.md`. What names it to nex and the CLI.
    pub file: String,
    /// Its title: the text's first `# ` heading, else what the index recorded, else the
    /// file's stem.
    pub title: String,
    /// Who started it; `None` when nothing recorded it (a file with no index entry).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<Author>,
    /// When it was started (unix ms; the file's mtime when nothing recorded it).
    pub started_at: u64,
    /// Who last edited it; `None` when it was changed outside nex, or nothing recorded it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_by: Option<Author>,
    /// When it was last edited (unix ms): the recorded edit, or the file's mtime when that's
    /// newer.
    pub edited_at: u64,
    /// Its ticked checkboxes (`- [x]`), and all of them (see [`checkboxes`]).
    #[serde(default)]
    pub checked: usize,
    #[serde(default)]
    pub boxes: usize,
}

/// The folder `dir`'s notes folder: `<dir>/.nex/notes`.
pub fn notes_dir(dir: &Path) -> PathBuf {
    dir.join(DIR)
}

/// How far past the recorded edit a file's mtime may be before it counts as changed outside
/// nex (writing the file and recording the edit are not at the same instant).
const SLACK_MS: u64 = 2000;

/// What the index records of one note.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    title: String,
    started_by: Option<Author>,
    started_at: u64,
    edited_by: Option<Author>,
    edited_at: u64,
    /// The key the note was made with, see `create_keyed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    key: Option<String>,
}

/// The sidecar's contents.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Index {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    notes: BTreeMap<String, Entry>,
}

/// What [`ensure_dir`] writes to [`GITIGNORE`]: nex's files, never the notes.
const GITIGNORE_TEXT: &str = "# nex's bookkeeping; the notes (*.md) are yours to commit.\n.lock\nindex.json\n.*.tmp\n";

/// Make `dir`'s notes folder, with a [`GITIGNORE`] for nex's bookkeeping files unless it has
/// one (whatever it holds).
fn ensure_dir(dir: &Path) -> io::Result<()> {
    let folder = notes_dir(dir);
    std::fs::create_dir_all(&folder)?;
    match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(GITIGNORE)) {
        Ok(mut f) => f.write_all(GITIGNORE_TEXT.as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(e),
    }
}

/// A temporary name for writing `target` in the notes folder: dot-first so `list` skips it,
/// and its own for every write, so concurrent writers never share one.
fn tmp_name(target: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!(".{target}.{}.{}.tmp", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// The folder's lock, held until it's dropped: one writer at a time changes the index.
struct Lock {
    #[cfg(unix)]
    _file: std::fs::File,
    /// How long taking it waited, in ms: a write's time is the caller's `now` plus this, so
    /// a save that waited isn't taken for an edit made outside nex (see `SLACK_MS`).
    waited: u64,
}

/// Take the lock of `dir`'s notes folder (which must exist), waiting for whoever holds it.
#[cfg(unix)]
fn lock(dir: &Path) -> io::Result<Lock> {
    let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(notes_dir(dir).join(".lock"))?;
    let start = std::time::Instant::now();
    while !crate::sys::try_lock(&file) {
        if start.elapsed() > std::time::Duration::from_secs(10) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the notes folder is locked by another writer"));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    Ok(Lock { _file: file, waited: u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX) })
}

/// Without file locks (not unix), writers just go one after another as they happen to.
#[cfg(not(unix))]
fn lock(_dir: &Path) -> io::Result<Lock> {
    Ok(Lock { waited: 0 })
}

/// The index of `dir`'s notes; empty when it's missing or doesn't parse.
fn load_index(dir: &Path) -> Index {
    std::fs::read_to_string(notes_dir(dir).join(INDEX)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Write the index: to a temporary file in the same folder, then over the real one.
fn store_index(dir: &Path, index: &mut Index) -> io::Result<()> {
    index.version = 1;
    let folder = notes_dir(dir);
    let tmp = folder.join(tmp_name(INDEX));
    let json = serde_json::to_string_pretty(index).map_err(io::Error::other)?;
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, folder.join(INDEX))
}

/// The lines of `text` that aren't in fenced code (the fence lines themselves aren't either).
fn prose_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut fenced = false;
    text.lines().filter(move |line| {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            return false;
        }
        !fenced
    })
}

/// `title` as a file stem: lowercase ASCII letters and digits, every other run of characters
/// one `-`, none at either end, at most 60 characters; `untitled` when nothing is left.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.truncate(60);
    let out = out.trim_end_matches('-');
    if out.is_empty() { UNTITLED.to_lowercase() } else { out.to_string() }
}

/// The text's title: its first line that is a level-1 heading (`# Title`), trimmed, outside
/// fenced code; `None` when it has none or it's empty.
pub fn title_of(text: &str) -> Option<String> {
    let title = prose_lines(text).find_map(|l| l.strip_prefix("# "))?.trim();
    (!title.is_empty()).then(|| title.to_string())
}

/// Whether `line` is a checkbox list item, and if so whether it's ticked.
fn checkbox(line: &str) -> Option<bool> {
    let t = line.trim_start_matches([' ', '\t']);
    let after_marker = match t.as_bytes().first()? {
        b'-' | b'*' | b'+' => &t[1..],
        b'0'..=b'9' => {
            let digits = t.bytes().take_while(u8::is_ascii_digit).count();
            let rest = &t[digits..];
            rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?
        }
        _ => return None,
    };
    let b = after_marker.strip_prefix(' ')?.strip_prefix('[')?;
    let mark = b.chars().next()?;
    let rest = &b[mark.len_utf8()..];
    let rest = rest.strip_prefix(']')?;
    if !(rest.is_empty() || rest.starts_with(' ')) {
        return None;
    }
    match mark {
        ' ' => Some(false),
        'x' | 'X' => Some(true),
        _ => None,
    }
}

/// `(ticked, all)`: the text's checkbox list items (`- [ ]`, `- [x]`, `* [X]`, `1. [ ]`, at
/// any indent), outside fenced code.
pub fn checkboxes(text: &str) -> (usize, usize) {
    prose_lines(text).filter_map(checkbox).fold((0, 0), |(ticked, all), t| (ticked + usize::from(t), all + 1))
}

/// `file` is a name in the notes folder: no folders in it, and `.md`.
fn check_name(file: &str) -> io::Result<()> {
    if file.contains('/') || file.contains("..") || !file.ends_with(".md") {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{file:?} isn't a note file name")));
    }
    Ok(())
}

fn mtime_ms(meta: &std::fs::Metadata) -> u64 {
    meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The note `file` with `text`, as `entry` records it; `mtime` is the file's, to notice an
/// edit made outside nex (none: trust the entry).
fn note_of(file: &str, text: &str, entry: Option<&Entry>, mtime: Option<u64>) -> Note {
    let (checked, boxes) = checkboxes(text);
    let stem = file.strip_suffix(".md").unwrap_or(file);
    let fallback = mtime.unwrap_or(0);
    let title = title_of(text).or_else(|| entry.map(|e| e.title.clone())).unwrap_or_else(|| stem.to_string());
    let (started_by, started_at, edited_by, edited_at) = match entry {
        Some(e) if mtime.is_none_or(|m| m <= e.edited_at + SLACK_MS) => (e.started_by.clone(), e.started_at, e.edited_by.clone(), e.edited_at),
        Some(e) => (e.started_by.clone(), e.started_at, None, fallback),
        None => (None, fallback, None, fallback),
    };
    Note { file: file.to_string(), title, started_by, started_at, edited_by, edited_at, checked, boxes }
}

/// Every note in `dir`, the latest edited first. A folder with no notes folder has none.
pub fn list(dir: &Path) -> io::Result<Vec<Note>> {
    let folder = notes_dir(dir);
    if !folder.exists() {
        return Ok(Vec::new());
    }
    let index = load_index(dir);
    let mut notes = Vec::new();
    for item in std::fs::read_dir(&folder)? {
        let Ok(item) = item else { continue };
        let Ok(name) = item.file_name().into_string() else { continue };
        if name.starts_with('.') || !name.ends_with(".md") {
            continue;
        }
        let Ok(meta) = item.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(item.path()) else { continue };
        notes.push(note_of(&name, &text, index.notes.get(&name), Some(mtime_ms(&meta))));
    }
    notes.sort_by(|a, b| b.edited_at.cmp(&a.edited_at).then_with(|| a.file.cmp(&b.file)));
    Ok(notes)
}

/// The note `file`'s text.
pub fn read(dir: &Path, file: &str) -> io::Result<String> {
    check_name(file)?;
    std::fs::read_to_string(notes_dir(dir).join(file))
}

/// Write a new file for `slug` under the first free name, never over anything.
fn write_new(dir: &Path, index: &Index, slug: &str, text: &str) -> io::Result<String> {
    let folder = notes_dir(dir);
    for n in 1.. {
        let name = if n == 1 { format!("{slug}.md") } else { format!("{slug}-{n}.md") };
        if index.notes.contains_key(&name) {
            continue;
        }
        match std::fs::OpenOptions::new().write(true).create_new(true).open(folder.join(&name)) {
            Ok(mut f) => {
                f.write_all(text.as_bytes())?;
                return Ok(name);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    unreachable!("an unbounded loop returns or fails")
}

/// Make a note in `dir` titled `title` (blank: [`UNTITLED`]) by `by` at `now`: its file is
/// `<slug>.md` (`<slug>-2.md`, … when taken) holding `# <title>`, a blank line and `body`
/// (just `body` when it starts with a `# ` heading of its own, whose title it then has).
pub fn create(dir: &Path, title: &str, body: &str, by: &Author, now: u64) -> io::Result<Note> {
    create_keyed(dir, title, body, by, now, None)
}

/// [`create`], made at most once for `key`: when the folder's index records a note made
/// with `key` whose file is still there, that note, unchanged; else a new one, recorded with
/// `key`. A client retrying a make whose answer it lost sends the same key.
pub fn create_keyed(dir: &Path, title: &str, body: &str, by: &Author, now: u64, key: Option<&str>) -> io::Result<Note> {
    let title = Some(title.trim()).filter(|t| !t.is_empty()).unwrap_or(UNTITLED);
    let (title, text) = match title_of_leading(body) {
        Some(own) => (own, body.to_string()),
        None if body.is_empty() => (title.to_string(), format!("# {title}\n")),
        None => (title.to_string(), format!("# {title}\n\n{body}")),
    };
    make(dir, title, &text, by, now, key)
}

/// Make a note in `dir` holding exactly `text` (a note's whole text, as a pane had it), by
/// `by` at `now`: titled by its first `# ` heading wherever it is (else [`UNTITLED`]), its
/// file named for that title as in [`create`].
pub fn remake(dir: &Path, text: &str, by: &Author, now: u64) -> io::Result<Note> {
    remake_keyed(dir, text, by, now, None)
}

/// [`remake`], made at most once for `key`, as [`create_keyed`].
pub fn remake_keyed(dir: &Path, text: &str, by: &Author, now: u64, key: Option<&str>) -> io::Result<Note> {
    make(dir, title_of(text).unwrap_or_else(|| UNTITLED.to_string()), text, by, now, key)
}

/// Write a new note titled `title` holding `text`, under the folder's lock. With a `key`
/// whose note (recorded in the index) still has its file, that note, and nothing written.
fn make(dir: &Path, title: String, text: &str, by: &Author, now: u64, key: Option<&str>) -> io::Result<Note> {
    ensure_dir(dir)?;
    let lock = lock(dir)?;
    let now = now.saturating_add(lock.waited);
    let mut index = load_index(dir);
    if let Some(k) = key {
        for (file, entry) in &index.notes {
            if entry.key.as_deref() != Some(k) {
                continue;
            }
            if let Ok(had) = std::fs::read_to_string(notes_dir(dir).join(file)) {
                return Ok(note_of(file, &had, Some(entry), None));
            }
        }
    }
    let file = write_new(dir, &index, &slug(&title), text)?;
    let entry =
        Entry { title, started_by: Some(by.clone()), started_at: now, edited_by: Some(by.clone()), edited_at: now, key: key.map(String::from) };
    let note = note_of(&file, text, Some(&entry), None);
    index.notes.insert(file, entry);
    store_index(dir, &mut index)?;
    Ok(note)
}

/// The title of `body` when it starts (past blank lines) with a `# ` heading line.
fn title_of_leading(body: &str) -> Option<String> {
    let first = body.trim_start().lines().next()?;
    first.starts_with("# ").then(|| title_of(first)).flatten()
}

/// Whether `stem` is `slug`'s file stem: the slug itself, or with a `-N` after it.
fn is_stem_of(stem: &str, slug: &str) -> bool {
    stem == slug || stem.strip_prefix(slug).and_then(|r| r.strip_prefix('-')).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Write `text` as note `file`'s text, edited by `by` at `now`. When its title's slug is no
/// longer the file's, the file is renamed to the new slug (made unique as in [`create`];
/// never over another note). Returns the note, under its file name now.
pub fn save(dir: &Path, file: &str, text: &str, by: &Author, now: u64) -> io::Result<Note> {
    match save_checked(dir, file, None, text, by, now)? {
        Saved::Written(note) | Saved::Changed { note, .. } => Ok(note),
    }
}

/// `file` with its `-N` suffix removed: the stem a heading-less note's title falls back to.
fn base_stem(file: &str) -> String {
    let stem = file.strip_suffix(".md").unwrap_or(file);
    match stem.rsplit_once('-') {
        Some((left, n)) if !left.is_empty() && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => left.to_string(),
        _ => stem.to_string(),
    }
}

/// What `save` and `save_over` share: under the folder's lock, write `text` as `file`'s text
/// (when `base` is given, only while the file still holds it).
fn save_checked(dir: &Path, file: &str, base: Option<&str>, text: &str, by: &Author, now: u64) -> io::Result<Saved> {
    check_name(file)?;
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
    let title = title_of(text).or_else(|| old.as_ref().map(|e| e.title.clone())).unwrap_or_else(|| base_stem(file));
    let stem = file.strip_suffix(".md").unwrap_or(file);
    let new_file = if is_stem_of(stem, &slug(&title)) {
        let tmp = folder.join(tmp_name(file));
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })?;
        file.to_string()
    } else {
        let name = write_new(dir, &index, &slug(&title), text)?;
        std::fs::remove_file(&path)?;
        name
    };
    let entry = Entry {
        title,
        started_by: old.as_ref().and_then(|e| e.started_by.clone()),
        started_at: old.as_ref().map_or(first_seen, |e| e.started_at),
        edited_by: Some(by.clone()),
        edited_at: now,
        key: old.as_ref().and_then(|e| e.key.clone()),
    };
    index.notes.remove(file);
    let note = note_of(&new_file, text, Some(&entry), None);
    index.notes.insert(new_file, entry);
    store_index(dir, &mut index)?;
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

/// Where note `old` is now that its file is gone (renamed by a new title, outside this
/// writer): the listed note started at the same time by the same author, if one is. A note
/// nothing had recorded (no `started_by`; its `started_at` is its file's time, which another
/// such note can share) is never followed: `None`.
pub fn find_moved(dir: &Path, old: &Note) -> io::Result<Option<Note>> {
    if old.started_by.is_none() {
        return Ok(None);
    }
    Ok(moved_from(old, list(dir)?))
}

/// The one of `listed` that note `old` became under another name, as [`find_moved`] matches
/// it: for a listing of a folder on another machine too. `None` for a note nothing had
/// recorded.
pub fn moved_from(old: &Note, listed: Vec<Note>) -> Option<Note> {
    old.started_by.as_ref()?;
    listed.into_iter().find(|n| n.file != old.file && n.started_at == old.started_at && n.started_by == old.started_by)
}

/// Delete note `file` of `dir`: its file and its index entry, under the folder's lock. A
/// missing file is `NotFound` (its index entry, if any, is dropped all the same).
pub fn delete(dir: &Path, file: &str) -> io::Result<()> {
    check_name(file)?;
    let folder = notes_dir(dir);
    let missing = || io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"));
    if !folder.is_dir() {
        return Err(missing());
    }
    let _lock = lock(dir)?;
    remove_locked(dir, file)
}

/// [`delete`], with the folder's lock held.
fn remove_locked(dir: &Path, file: &str) -> io::Result<()> {
    let gone = match std::fs::remove_file(notes_dir(dir).join(file)) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        // Still there: its entry (author, dates) stays too.
        Err(e) => return Err(e),
    };
    let mut index = load_index(dir);
    // The file is gone either way; an index that can't be written only keeps a stale entry,
    // which `list` ignores, so it never fails a delete that happened.
    if index.notes.remove(file).is_some() {
        let _ = store_index(dir, &mut index);
    }
    if gone { Ok(()) } else { Err(io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"))) }
}

/// Which note a note is, whatever its file is called now: when it was started, and by whom.
/// A file name alone doesn't say: a retitle renames a note, and the next one made or
/// retitled can take the old name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Identity {
    pub started_at: u64,
    /// `None` for a note nothing had recorded: then `started_at` is its file's time, which
    /// another such note can share, and which changes when the file is written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_by: Option<Author>,
}

impl Identity {
    pub fn of(note: &Note) -> Identity {
        Identity { started_at: note.started_at, started_by: note.started_by.clone() }
    }

    pub fn is(&self, note: &Note) -> bool {
        note.started_at == self.started_at && note.started_by == self.started_by
    }
}

/// Delete the note `identity` of `dir`, last seen as `file`, and say what its file was
/// called: the check and the delete happen under the folder's lock, so a note that takes
/// the name meanwhile is never the one deleted. When `file` is another note by now, the one
/// asked for is deleted where it is (never one nothing recorded, see [`moved_from`]).
/// `NotFound` when it isn't there; `Other`, saying so, when `file` is there and nothing
/// recorded can tell whether it is the same note.
pub fn delete_if(dir: &Path, file: &str, identity: &Identity) -> io::Result<String> {
    check_name(file)?;
    let missing = || io::Error::new(io::ErrorKind::NotFound, format!("no note {file}"));
    if !notes_dir(dir).is_dir() {
        return Err(missing());
    }
    let _lock = lock(dir)?;
    let listed = list(dir)?;
    let named = listed.iter().find(|n| n.file == file);
    let name = if named.is_some_and(|n| identity.is(n)) {
        file.to_string()
    } else {
        let unrecorded = named.is_some() && identity.started_by.is_none();
        let old = Note {
            file: file.to_string(),
            title: String::new(),
            started_by: identity.started_by.clone(),
            started_at: identity.started_at,
            edited_by: None,
            edited_at: 0,
            checked: 0,
            boxes: 0,
        };
        match moved_from(&old, listed) {
            Some(note) => note.file,
            None if unrecorded => return Err(io::Error::other("it changed since you asked, and nothing records which note it is")),
            None => return Err(missing()),
        }
    };
    remove_locked(dir, &name)?;
    Ok(name)
}

/// The note `name` names: its file name, its file's stem, or its title (case ignored), in
/// that order.
pub fn find(dir: &Path, name: &str) -> io::Result<Option<Note>> {
    let mut notes = list(dir)?;
    let stem = name.strip_suffix(".md").unwrap_or(name);
    let at = notes
        .iter()
        .position(|n| n.file == name)
        .or_else(|| notes.iter().position(|n| n.file.strip_suffix(".md") == Some(stem)))
        .or_else(|| notes.iter().position(|n| n.title.eq_ignore_ascii_case(name)));
    Ok(at.map(|i| notes.swap_remove(i)))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testing::tmp;
    use crate::util::now_ms;

    fn agent() -> Author {
        Author::Agent { name: "builder".into(), cli: Some("claude".into()) }
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Release checklist — v0.21.0"), "release-checklist-v0-21-0");
        assert_eq!(slug("  ##  "), "untitled");
        assert_eq!(slug("Wave 5 ideas"), "wave-5-ideas");
        assert!(slug(&"word ".repeat(40)).len() <= 60);
        assert!(!slug(&"word ".repeat(40)).ends_with('-'));
    }

    #[test]
    fn titles() {
        assert_eq!(title_of("intro\n# First\n# Second\n").as_deref(), Some("First"));
        assert_eq!(title_of("## Not this\n#Nor this\n"), None);
        assert_eq!(title_of("```\n# in a fence\n```\n# Real  \n").as_deref(), Some("Real"));
        assert_eq!(title_of("~~~\n# in a fence\n~~~\n"), None);
        assert_eq!(title_of("# \n"), None);
        assert_eq!(title_of("nothing"), None);
    }

    #[test]
    fn counting_checkboxes() {
        assert_eq!(checkboxes("- [ ] a\n* [x] b\n1. [X] c\n  \t- [ ] d\n2) [ ] e\n+ [x]"), (3, 6));
        assert_eq!(checkboxes("```\n- [ ] no\n```\n"), (0, 0));
        assert_eq!(checkboxes("-[ ] no\n- [ ]x no\n- [] no\n- [y] no\n"), (0, 0));
        // A mark of more than one byte is no checkbox, and no panic.
        assert_eq!(checkboxes("- [✓] tick\n- [é]\n* [日] x\n"), (0, 0));
    }

    #[test]
    fn create_lists_and_never_overwrites() {
        let dir = tmp("notes-create");
        let note = create(&dir, "Wave 5 ideas", "- [ ] one\n", &agent(), now_ms()).unwrap();
        assert_eq!(note.file, "wave-5-ideas.md");
        assert_eq!(read(&dir, &note.file).unwrap(), "# Wave 5 ideas\n\n- [ ] one\n");
        let again = create(&dir, "Wave 5 ideas", "", &Author::You, now_ms()).unwrap();
        assert_eq!(again.file, "wave-5-ideas-2.md");
        assert_eq!(read(&dir, &again.file).unwrap(), "# Wave 5 ideas\n");
        let blank = create(&dir, "  ", "", &Author::You, 5).unwrap();
        assert_eq!((blank.file.as_str(), blank.title.as_str()), ("untitled.md", UNTITLED));
        let listed = list(&dir).unwrap();
        assert_eq!(listed.len(), 3);
        let first = listed.iter().find(|n| n.file == "wave-5-ideas.md").unwrap();
        assert_eq!(first.title, "Wave 5 ideas");
        assert_eq!(first.started_by, Some(agent()));
        assert_eq!(first.edited_by, Some(agent()));
        assert_eq!((first.checked, first.boxes), (0, 1));
        assert_eq!(first.started_at, first.edited_at);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_body_with_its_own_heading_is_kept_verbatim() {
        let dir = tmp("notes-heading");
        let note = create(&dir, "Ignored", "\n# Mine\n\ntext\n", &Author::You, now_ms()).unwrap();
        assert_eq!((note.file.as_str(), note.title.as_str()), ("mine.md", "Mine"));
        assert_eq!(read(&dir, "mine.md").unwrap(), "\n# Mine\n\ntext\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_keeps_or_renames() {
        let dir = tmp("notes-save");
        let t = now_ms();
        create(&dir, "Plan", "", &Author::You, t).unwrap();
        create(&dir, "Other", "", &Author::You, t).unwrap();

        let same = save(&dir, "plan.md", "# Plan\n\nmore\n", &agent(), t + 10).unwrap();
        assert_eq!(same.file, "plan.md");
        assert_eq!(same.edited_by, Some(agent()));
        assert_eq!(same.started_by, Some(Author::You));

        let moved = save(&dir, "plan.md", "# Better plan\n", &agent(), t + 20).unwrap();
        assert_eq!(moved.file, "better-plan.md");
        assert!(!notes_dir(&dir).join("plan.md").exists());
        assert!(!load_index(&dir).notes.contains_key("plan.md"));
        let found = find(&dir, "better-plan").unwrap().unwrap();
        assert_eq!((found.started_by, found.edited_by), (Some(Author::You), Some(agent())));

        let clash = save(&dir, "better-plan.md", "# Other\n", &agent(), t + 30).unwrap();
        assert_eq!(clash.file, "other-2.md");
        assert_eq!(read(&dir, "other.md").unwrap(), "# Other\n");
        // A numbered file keeps its name while its title's slug still fits.
        assert_eq!(save(&dir, "other-2.md", "# Other\n\nx\n", &agent(), t + 40).unwrap().file, "other-2.md");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_outside_edit_has_no_author() {
        let dir = tmp("notes-outside");
        let t = now_ms();
        create(&dir, "Plan", "", &Author::You, t).unwrap();
        let later = std::time::SystemTime::now() + Duration::from_secs(10);
        std::fs::File::options().write(true).open(notes_dir(&dir).join("plan.md")).unwrap().set_modified(later).unwrap();
        let note = list(&dir).unwrap().remove(0);
        assert_eq!(note.edited_by, None);
        assert_eq!(note.edited_at, u64::try_from(later.duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap());
        assert_eq!(note.started_by, Some(Author::You));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_or_corrupt_index_is_no_error() {
        let dir = tmp("notes-index");
        create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
        let index = notes_dir(&dir).join(INDEX);
        std::fs::remove_file(&index).unwrap();
        let notes = list(&dir).unwrap();
        assert_eq!((notes.len(), notes[0].started_by.clone()), (1, None));
        std::fs::write(&index, "{nope").unwrap();
        assert_eq!(list(&dir).unwrap()[0].started_by, None);
        save(&dir, "plan.md", "# Plan\nx\n", &agent(), now_ms()).unwrap();
        let fixed: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&index).unwrap()).unwrap();
        assert_eq!(fixed["version"], 1);
        // Who started it is still unknown; who edited it isn't.
        assert!(fixed["notes"]["plan.md"]["started_by"].is_null());
        assert_eq!(fixed["notes"]["plan.md"]["edited_by"]["kind"], "agent");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_save_that_waited_for_the_lock_is_still_nexs() {
        let dir = tmp("notes-lock-wait");
        let made = create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
        let held = lock(&dir).unwrap();
        let (d, f) = (dir.clone(), made.file.clone());
        let saver = std::thread::spawn(move || save(&d, &f, "# Plan\nx\n", &agent(), now_ms()).unwrap());
        std::thread::sleep(Duration::from_millis(SLACK_MS + 300));
        drop(held);
        saver.join().unwrap();
        let listed = list(&dir).unwrap().remove(0);
        assert_eq!(listed.edited_by, Some(agent()), "taken for an edit outside nex");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_remade_note_keeps_its_text_as_it_was() {
        let dir = tmp("notes-remake");
        let text = "intro line\n\n# Plan\n\n- [ ] one\n";
        let note = remake(&dir, text, &Author::You, now_ms()).unwrap();
        assert_eq!((note.file.as_str(), note.title.as_str()), ("plan.md", "Plan"));
        assert_eq!(read(&dir, &note.file).unwrap(), text);
        let bare = remake(&dir, "just words\n", &Author::You, now_ms()).unwrap();
        assert_eq!(read(&dir, &bare.file).unwrap(), "just words\n");
        assert_eq!(bare.title, UNTITLED);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_note_nothing_recorded_is_not_followed_after_a_rename() {
        let dir = tmp("notes-moved-unrecorded");
        std::fs::create_dir_all(notes_dir(&dir)).unwrap();
        std::fs::write(notes_dir(&dir).join("ideas.md"), "# Ideas\n").unwrap();
        let seen = list(&dir).unwrap().remove(0);
        assert_eq!(seen.started_by, None);
        // An agent retitles it: the file is renamed, and the index records it for the first time.
        save(&dir, "ideas.md", "# Better ideas\n", &agent(), now_ms()).unwrap();
        // Its `started_at` is only its file's time, which another unindexed note can share:
        // never followed.
        assert!(find_moved(&dir, &seen).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_markdown_files_are_notes() {
        let dir = tmp("notes-only-md");
        assert!(list(&dir).unwrap().is_empty());
        let folder = notes_dir(&dir);
        std::fs::create_dir_all(folder.join("sub.md")).unwrap();
        std::fs::write(folder.join("README.txt"), "x").unwrap();
        std::fs::write(folder.join(".hidden.md"), "x").unwrap();
        std::fs::write(folder.join("real.md"), "no heading\n").unwrap();
        let notes = list(&dir).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].file.as_str(), notes[0].title.as_str()), ("real.md", "real"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_with_folders_are_refused() {
        let dir = tmp("notes-names");
        for bad in ["../x.md", "a/b.md", "plain.txt"] {
            assert_eq!(read(&dir, bad).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad}");
            assert_eq!(save(&dir, bad, "# x", &Author::You, 1).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad}");
        }
        assert_eq!(save(&dir, "missing.md", "# x", &Author::You, 1).unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finding_by_file_stem_or_title() {
        let dir = tmp("notes-find");
        create(&dir, "Release Checklist", "", &Author::You, now_ms()).unwrap();
        for name in ["release-checklist.md", "release-checklist", "release checklist"] {
            assert_eq!(find(&dir, name).unwrap().unwrap().file, "release-checklist.md", "{name}");
        }
        assert!(find(&dir, "nope").unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_a_note_removes_its_file_and_entry() {
        let dir = tmp("notes-delete");
        let gone = create(&dir, "Gone", "", &agent(), now_ms()).unwrap();
        let kept = create(&dir, "Kept", "", &agent(), now_ms()).unwrap();
        delete(&dir, &gone.file).unwrap();
        assert!(!notes_dir(&dir).join(&gone.file).exists());
        assert!(!load_index(&dir).notes.contains_key(&gone.file));
        let listed = list(&dir).unwrap();
        assert_eq!(listed.iter().map(|n| n.file.as_str()).collect::<Vec<_>>(), [kept.file.as_str()]);
        assert!(load_index(&dir).notes.contains_key(&kept.file));
        assert_eq!(delete(&dir, &gone.file).unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_a_missing_file_drops_its_stale_entry() {
        let dir = tmp("notes-delete-stale");
        let note = create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
        std::fs::remove_file(notes_dir(&dir).join(&note.file)).unwrap();
        assert!(load_index(&dir).notes.contains_key(&note.file));
        assert_eq!(delete(&dir, &note.file).unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!load_index(&dir).notes.contains_key(&note.file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_removal_keeps_the_index_entry() {
        let dir = tmp("notes-delete-fails");
        let note = create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
        // Something `remove_file` can't remove, and isn't `NotFound`: a folder of that name.
        let path = notes_dir(&dir).join(&note.file);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let err = delete(&dir, &note.file).unwrap_err();
        assert_ne!(err.kind(), io::ErrorKind::NotFound);
        assert!(load_index(&dir).notes.contains_key(&note.file), "the entry stays while the note might");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleting_a_name_with_a_folder_is_refused() {
        let dir = tmp("notes-delete-bad");
        create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
        assert_eq!(delete(&dir, "../x.md").unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(md_count(&dir), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(notes_dir(dir)).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".tmp")).collect()
    }

    #[test]
    fn concurrent_creates_all_land() {
        let dir = tmp("notes-race-create");
        let threads: Vec<_> = (0..2)
            .map(|t| {
                let dir = dir.clone();
                std::thread::spawn(move || {
                    for i in 0..50 {
                        create(&dir, &format!("Note {t} {i}"), "", &agent(), now_ms()).unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        let notes = list(&dir).unwrap();
        assert_eq!(notes.len(), 100);
        assert!(notes.iter().all(|n| n.started_by.is_some()));
        assert!(leftovers(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_and_creates_together_keep_the_index() {
        let dir = tmp("notes-race-save");
        create(&dir, "Plan", "", &Author::You, now_ms()).unwrap();
        let saver = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                for i in 0..50 {
                    save(&dir, "plan.md", &format!("# Plan\n\n{i}\n"), &agent(), now_ms()).unwrap();
                }
            })
        };
        for i in 0..50 {
            create(&dir, &format!("Other {i}"), "", &Author::You, now_ms()).unwrap();
        }
        saver.join().unwrap();
        let index: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap()).unwrap();
        assert_eq!(index["notes"].as_object().unwrap().len(), 51);
        assert!(leftovers(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_note_without_a_heading_keeps_its_name() {
        let dir = tmp("notes-no-heading");
        let folder = notes_dir(&dir);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("notes.md"), "old\n").unwrap();
        std::fs::write(folder.join("my-plan-2.md"), "old\n").unwrap();
        assert_eq!(save(&dir, "notes.md", "just text\n", &agent(), now_ms()).unwrap().file, "notes.md");
        assert_eq!(save(&dir, "my-plan-2.md", "just text\n", &agent(), now_ms()).unwrap().file, "my-plan-2.md");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_over_a_base() {
        let dir = tmp("notes-save-over");
        let t = now_ms();
        create(&dir, "Plan", "", &Author::You, t).unwrap();
        let base = read(&dir, "plan.md").unwrap();
        let Saved::Written(note) = save_over(&dir, "plan.md", &base, "# Plan\n\nmine\n", &agent(), t + 1).unwrap() else { panic!("written") };
        assert_eq!(note.edited_by, Some(agent()));
        assert_eq!(read(&dir, "plan.md").unwrap(), "# Plan\n\nmine\n");

        save(&dir, "plan.md", "# Plan\n\ntheirs\n", &Author::You, t + 2).unwrap();
        match save_over(&dir, "plan.md", "# Plan\n\nmine\n", "# Plan\n\nlost\n", &agent(), t + 3).unwrap() {
            Saved::Changed { text, note } => {
                assert_eq!(text, "# Plan\n\ntheirs\n");
                assert_eq!(note.file, "plan.md");
            }
            Saved::Written(_) => panic!("must not overwrite"),
        }
        assert_eq!(read(&dir, "plan.md").unwrap(), "# Plan\n\ntheirs\n");
        assert_eq!(save_over(&dir, "gone.md", "", "# x", &agent(), t).unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finding_a_renamed_note() {
        let dir = tmp("notes-moved");
        let t = now_ms();
        let old = create(&dir, "Plan", "", &Author::You, t).unwrap();
        save(&dir, "plan.md", "# Better plan\n", &agent(), t + 1).unwrap();
        assert_eq!(find_moved(&dir, &old).unwrap().unwrap().file, "better-plan.md");
        std::fs::remove_file(notes_dir(&dir).join("better-plan.md")).unwrap();
        assert!(find_moved(&dir, &old).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn md_count(dir: &Path) -> usize {
        std::fs::read_dir(notes_dir(dir)).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".md")).count()
    }

    #[test]
    fn a_keyed_make_is_made_once() {
        let dir = tmp("notes-keyed");
        let a = create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), Some("k1")).unwrap();
        let b = create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), Some("k1")).unwrap();
        assert_eq!(a.file, b.file);
        assert_eq!(md_count(&dir), 1);
        let c = create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), Some("k2")).unwrap();
        assert_ne!(c.file, a.file);
        create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), None).unwrap();
        create_keyed(&dir, "Plan", "x\n", &agent(), now_ms(), None).unwrap();
        assert_eq!(md_count(&dir), 4);
        let _ = std::fs::remove_dir_all(&dir);

        let dir = tmp("notes-keyed-remake");
        let a = remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), Some("k1")).unwrap();
        let b = remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), Some("k1")).unwrap();
        assert_eq!(a.file, b.file);
        assert_eq!(md_count(&dir), 1);
        let c = remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), Some("k2")).unwrap();
        assert_ne!(c.file, a.file);
        remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), None).unwrap();
        remake_keyed(&dir, "# Plan\n", &agent(), now_ms(), None).unwrap();
        assert_eq!(md_count(&dir), 4);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_keyed_make_whose_note_was_saved_or_renamed_finds_it() {
        let dir = tmp("notes-keyed-saved");
        let t = now_ms();
        let first = create_keyed(&dir, "Plan", "", &agent(), t, Some("k1")).unwrap();
        let moved = save(&dir, &first.file, "# Better plan\n", &agent(), t + 1).unwrap();
        assert_eq!(moved.file, "better-plan.md");
        let again = create_keyed(&dir, "Plan", "", &agent(), t + 2, Some("k1")).unwrap();
        assert_eq!(again.file, "better-plan.md");
        assert_eq!(md_count(&dir), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_keyed_make_whose_file_is_gone_makes_it_anew() {
        let dir = tmp("notes-keyed-gone");
        let first = create_keyed(&dir, "Plan", "", &agent(), now_ms(), Some("k1")).unwrap();
        std::fs::remove_file(notes_dir(&dir).join(&first.file)).unwrap();
        let again = create_keyed(&dir, "Plan", "", &agent(), now_ms(), Some("k1")).unwrap();
        assert!(notes_dir(&dir).join(&again.file).exists());
        assert_eq!(md_count(&dir), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn find_moved_never_follows_an_unindexed_note() {
        let dir = tmp("notes-moved-unindexed");
        let folder = notes_dir(&dir);
        std::fs::create_dir_all(&folder).unwrap();
        let when = std::time::SystemTime::now() - std::time::Duration::from_secs(100);
        for name in ["a.md", "b.md"] {
            let mut f = std::fs::File::create(folder.join(name)).unwrap();
            f.write_all(format!("# {name}\n").as_bytes()).unwrap();
            f.set_modified(when).unwrap();
        }
        let listed = list(&dir).unwrap();
        let old = listed.iter().find(|n| n.file == "a.md").unwrap().clone();
        assert_eq!(old.started_by, None);
        std::fs::remove_file(folder.join("a.md")).unwrap();
        assert!(find_moved(&dir, &old).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The delete waits for the folder's lock before it looks: a writer holding it renames
    /// the note and gives its name to another, and the one asked for is deleted, not that.
    /// Unix only: the lock is a no-op elsewhere.
    #[test]
    #[cfg(unix)]
    fn a_delete_checks_the_note_under_the_lock() {
        let dir = tmp("notes-delete-if-locked");
        let made = create(&dir, "Plan", "old\n", &Author::You, 1_000).unwrap();
        let which = Identity::of(&made);
        let held = lock(&dir).unwrap();
        let at = (dir.clone(), made.file.clone());
        let delete = std::thread::spawn(move || delete_if(&at.0, &at.1, &which));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let folder = notes_dir(&dir);
        std::fs::rename(folder.join(&made.file), folder.join("better.md")).unwrap();
        std::fs::write(folder.join(&made.file), "# Plan\nnew\n").unwrap();
        let mut index = load_index(&dir);
        let entry = index.notes.remove(&made.file).unwrap();
        index.notes.insert("better.md".into(), entry);
        store_index(&dir, &mut index).unwrap();
        drop(held);
        assert_eq!(delete.join().unwrap().unwrap(), "better.md");
        assert!(std::fs::read_to_string(folder.join(&made.file)).unwrap().contains("new"));
        assert!(!folder.join("better.md").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_delete_of_an_unrecorded_note_that_changed_says_so_and_keeps_it() {
        let dir = tmp("notes-delete-if-changed");
        let folder = notes_dir(&dir);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("hand.md"), "# Hand\n").unwrap();
        let listed = list(&dir).unwrap();
        let which = Identity { started_at: listed[0].started_at - 5_000, started_by: None };
        let e = delete_if(&dir, "hand.md", &which).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Other);
        assert!(e.to_string().contains("changed since you asked"), "{e}");
        assert!(folder.join("hand.md").exists());
        assert_eq!(delete_if(&dir, "hand.md", &Identity::of(&listed[0])).unwrap(), "hand.md");
        assert_eq!(delete_if(&dir, "hand.md", &which).unwrap_err().kind(), io::ErrorKind::NotFound);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_notes_folder_ignores_nexs_files() {
        let dir = tmp("notes-gitignore");
        create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
        let ignore = notes_dir(&dir).join(GITIGNORE);
        let text = std::fs::read_to_string(&ignore).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.contains(&".lock") && lines.contains(&"index.json") && lines.contains(&".*.tmp"));
        assert!(!lines.iter().any(|l| l.contains("*.md") && !l.starts_with('#')));
        assert_eq!(list(&dir).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);

        let dir = tmp("notes-gitignore-own");
        std::fs::create_dir_all(notes_dir(&dir)).unwrap();
        std::fs::write(notes_dir(&dir).join(GITIGNORE), "mine\n").unwrap();
        create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
        assert_eq!(std::fs::read_to_string(notes_dir(&dir).join(GITIGNORE)).unwrap(), "mine\n");
        let _ = std::fs::remove_dir_all(&dir);

        let dir = tmp("notes-gitignore-late");
        create(&dir, "Plan", "", &agent(), now_ms()).unwrap();
        std::fs::remove_file(notes_dir(&dir).join(GITIGNORE)).unwrap();
        save(&dir, "plan.md", "# Plan\n\nx\n", &agent(), now_ms()).unwrap();
        assert!(notes_dir(&dir).join(GITIGNORE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
