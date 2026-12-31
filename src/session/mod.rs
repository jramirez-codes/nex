//! The window layout saved on quit and brought back on the next plain launch: every tab's
//! split tree, each pane's working directory, zoom and running command, focus, and the Files
//! tab. Stored as JSON in `$XDG_STATE_HOME/nex/session.json` (`~/.local/state/nex/session.json`),
//! or `~/Library/Application Support/nex/session.json` on macOS.
//!
//! The format is two sets of derived `serde` structs. Writing goes through small "wire" structs
//! whose fields are declared in the file's key order (alphabetical), so `to_json` writes the same
//! bytes it always has (`fixtures/*.json` pin them). Reading goes through tolerant `Raw*` structs
//! whose every field is a `Loose<T>` (missing, `null`, the wrong type, or good), so one bad field
//! never fails the whole parse; `sanitize()` then applies the rules: bad tabs are dropped, and
//! ratios, font sizes, indices and depth are clamped (`fixtures/inputs/*` pin what messy files read as).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::de::{IgnoredAny, MapAccess, Visitor, value::MapAccessDeserializer};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::pane::{Axis, Direction};

/// Format version written to and required in the file.
pub const VERSION: u32 = 1;

const RATIO_MIN: f32 = 0.05;
const RATIO_MAX: f32 = 0.95;
/// Most arguments, and bytes in all, a saved command may have; a real one is far smaller.
const COMMAND_MAX_ARGS: usize = 256;
const COMMAND_MAX_BYTES: usize = 16 * 1024;

/// Everything restored on launch.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    /// Terminal tabs, in title-bar order.
    pub tabs: Vec<TabState>,
    /// Index into `tabs`.
    pub active: usize,
    /// The Files tab, if it was open.
    pub explorer: Option<TabState>,
    /// Whether the Files tab was the one showing.
    pub explorer_active: bool,
}

/// One tab's split tree and focus.
#[derive(Clone, Debug, PartialEq)]
pub struct TabState {
    pub root: PaneNode,
    /// Index of the focused leaf in left-to-right (`Node::panes`) order.
    pub focused: usize,
    pub zoomed: bool,
}

/// A split tree mirroring `layout::Node`, with pane state at the leaves.
#[derive(Clone, Debug, PartialEq)]
pub enum PaneNode {
    Leaf(PaneState),
    Split { axis: Axis, ratio: f32, a: Box<PaneNode>, b: Box<PaneNode> },
}

/// What a pane needs to come back.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneState {
    pub kind: PaneKind,
    /// Working directory (terminal) or folder shown (explorer).
    pub cwd: Option<PathBuf>,
    /// Per-pane zoom override; `None` = the config's size.
    pub font_size: Option<f32>,
    /// What a terminal was running in its shell (`npm run dev`), run again on restore.
    /// `None` when it was at its prompt, and always for explorers.
    pub command: Option<Vec<String>>,
    /// Which of the window's sticky (pinned) panes this leaf is, if it is one: every tab's
    /// tree lists each (with its own place in each), and all leaves with the same number are
    /// one pane, opened once. Saved as `"sticky": true` plus `"pin": n` when `n` isn't 0, so
    /// a session with one pinned pane reads and writes as before multiple pins.
    pub sticky: Option<u32>,
    /// A pinned leaf's side and share of the window, saved only when a tab's panes share a
    /// pinned pane's band, as such a tab's tree may not tell; `None` otherwise.
    pub place: Option<(Direction, f32)>,
    /// A note pane's file in its folder (`cwd`): `plan.md`. `None` for every other kind.
    pub note: Option<String>,
    /// A note pane's host when its folder (`cwd`) is on one; `None` for a local note and
    /// every other kind.
    pub note_host: Option<crate::remote::SshTarget>,
}

pub use crate::pane::PaneKind;

impl Session {
    /// The session as JSON, including `"version"`.
    pub fn to_json(&self) -> String {
        let wire = SessionOut {
            active: self.active,
            explorer: self.explorer.as_ref().map(TabOut),
            explorer_active: self.explorer_active,
            tabs: self.tabs.iter().map(TabOut).collect(),
            version: VERSION,
        };
        serde_json::to_string_pretty(&wire).unwrap_or_default()
    }

    /// Parses and normalizes a session: tabs with an invalid tree are dropped, ratios, font
    /// sizes and indices are clamped. Errors on bad JSON, a wrong version, or nothing to restore.
    pub fn from_json(s: &str) -> Result<Session, String> {
        // Through a `Value` first: a repeated key keeps its last value, as it always has.
        let v: Value = serde_json::from_str(s).map_err(|e| format!("invalid JSON: {e}"))?;
        if !v.is_object() {
            return Err("not a JSON object".into());
        }
        let raw = RawSession::deserialize(v).map_err(|e| format!("invalid JSON: {e}"))?;
        raw.sanitize()
    }
}

impl PaneNode {
    /// The leaves in left-to-right order, matching `layout::Node::panes`.
    pub fn leaves(&self) -> Vec<&PaneState> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    fn collect<'a>(&'a self, out: &mut Vec<&'a PaneState>) {
        match self {
            PaneNode::Leaf(p) => out.push(p),
            PaneNode::Split { a, b, .. } => {
                a.collect(out);
                b.collect(out);
            }
        }
    }
}

// ---- Writing: the wire structs. Fields are declared in alphabetical order, which is the
// ---- order the file has always had its keys in, so the bytes written don't change.

#[derive(Serialize)]
struct SessionOut<'a> {
    active: usize,
    /// Written as `null` when there is no Files tab.
    explorer: Option<TabOut<'a>>,
    explorer_active: bool,
    tabs: Vec<TabOut<'a>>,
    version: u32,
}

struct TabOut<'a>(&'a TabState);

impl Serialize for TabOut<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a> {
            focused: usize,
            root: NodeOut<'a>,
            zoomed: bool,
        }
        Wire { focused: self.0.focused, root: NodeOut(&self.0.root), zoomed: self.0.zoomed }.serialize(s)
    }
}

struct NodeOut<'a>(&'a PaneNode);

impl Serialize for NodeOut<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Leaf<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            command: Option<&'a [String]>,
            #[serde(skip_serializing_if = "Option::is_none")]
            cwd: Option<String>,
            #[serde(skip_serializing_if = "Option::is_none")]
            font_size: Option<Short>,
            kind: &'static str,
            #[serde(skip_serializing_if = "Option::is_none")]
            note: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            note_host: Option<HostOut<'a>>,
            /// Only a number other than the first pin's 0.
            #[serde(skip_serializing_if = "Option::is_none")]
            pin: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            share: Option<Short>,
            #[serde(skip_serializing_if = "Option::is_none")]
            side: Option<&'static str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            sticky: Option<bool>,
        }
        #[derive(Serialize)]
        struct HostOut<'a> {
            destination: &'a str,
            opts: &'a [String],
        }
        #[derive(Serialize)]
        struct Split<'a> {
            a: NodeOut<'a>,
            axis: &'static str,
            b: NodeOut<'a>,
            ratio: Short,
        }
        match self.0 {
            PaneNode::Leaf(p) => Leaf {
                command: p.command.as_deref().filter(|_| p.kind == PaneKind::Terminal),
                cwd: p.cwd.as_ref().map(|c| c.to_string_lossy().into_owned()),
                font_size: p.font_size.map(Short),
                kind: p.kind.name(),
                note: p.note.as_deref().filter(|_| p.kind == PaneKind::Note),
                note_host: p.note_host.as_ref().filter(|_| p.kind == PaneKind::Note).map(|h| HostOut { destination: &h.destination, opts: &h.opts }),
                pin: p.sticky.filter(|&n| n != 0),
                share: p.place.filter(|_| p.sticky.is_some()).map(|(_, share)| Short(share)),
                side: p.place.filter(|_| p.sticky.is_some()).and_then(|(side, _)| SIDES.iter().find(|s| s.0 == side)).map(|s| s.1),
                sticky: p.sticky.map(|_| true),
            }
            .serialize(s),
            PaneNode::Split { axis, ratio, a, b } => {
                let axis = match axis {
                    Axis::Horizontal => "horizontal",
                    Axis::Vertical => "vertical",
                };
                Split { a: NodeOut(a), axis, b: NodeOut(b), ratio: Short(*ratio) }.serialize(s)
            }
        }
    }
}

/// An f32 written as [`short_f32`] does.
#[derive(Clone, Copy)]
struct Short(f32);

impl Serialize for Short {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        short_f32(self.0).serialize(s)
    }
}

/// An f32 as the shortest decimal that reads back as it (0.6, not 0.6000000238418579);
/// `null` when it isn't finite.
fn short_f32(x: f32) -> Value {
    x.to_string().parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or(Value::Null, Value::Number)
}

// ---- Reading: tolerant structs, then one `sanitize()` pass. A wrong type in one field must not
// ---- fail the whole parse, so every field says what it found and `sanitize()` decides.

/// What a field held: nothing, `null`, something of the wrong type, or a good `T`.
#[derive(Debug, Default)]
enum Loose<T> {
    #[default]
    Missing,
    Null,
    Bad,
    Ok(T),
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Loose<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Any<T> {
            Null(()),
            Ok(T),
            Bad(IgnoredAny),
        }
        Ok(match Any::<T>::deserialize(d)? {
            Any::Null(()) => Loose::Null,
            Any::Ok(v) => Loose::Ok(v),
            Any::Bad(_) => Loose::Bad,
        })
    }
}

impl<T> Loose<T> {
    fn ok(self) -> Option<T> {
        match self {
            Loose::Ok(v) => Some(v),
            _ => None,
        }
    }
}

/// A `T` read only from a JSON object (a derived struct would take an array too).
struct Obj<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Obj<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for V<T> {
            type Value = Obj<T>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Obj<T>, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Obj)
            }
        }
        d.deserialize_map(V(std::marker::PhantomData))
    }
}

type RawTabs = Loose<Vec<Loose<Obj<RawTab>>>>;

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSession {
    active: Loose<u64>,
    explorer: Loose<Obj<RawTab>>,
    explorer_active: Loose<bool>,
    tabs: RawTabs,
    version: Loose<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawTab {
    focused: Loose<u64>,
    root: Loose<Box<Obj<RawNode>>>,
    zoomed: Loose<bool>,
}

/// A leaf or a split, whichever its keys say; every field is optional.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawNode {
    a: Loose<Box<Obj<RawNode>>>,
    axis: Loose<String>,
    b: Loose<Box<Obj<RawNode>>>,
    command: Loose<Vec<Loose<String>>>,
    cwd: Loose<String>,
    font_size: Loose<f64>,
    kind: Loose<String>,
    note: Loose<String>,
    note_host: Loose<Obj<RawHost>>,
    pin: Loose<u64>,
    ratio: Loose<f64>,
    share: Loose<f64>,
    side: Loose<String>,
    sticky: Loose<bool>,
}

/// A note's host as saved: how to `ssh` to it again.
#[derive(Deserialize, Default)]
#[serde(default)]
struct RawHost {
    destination: Loose<String>,
    opts: Loose<Vec<Loose<String>>>,
}

impl RawSession {
    fn sanitize(self) -> Result<Session, String> {
        match self.version {
            Loose::Ok(n) if n == u64::from(VERSION) => {}
            Loose::Ok(n) => return Err(format!("unsupported version {n}")),
            _ => return Err("missing version".into()),
        }
        let tabs: Vec<TabState> = self.tabs.ok().map(|t| t.into_iter().filter_map(sanitize_tab).collect()).unwrap_or_default();
        let explorer = sanitize_tab(self.explorer);
        if tabs.is_empty() && explorer.is_none() {
            return Err("no tabs".into());
        }
        let active = (self.active.ok().unwrap_or(0) as usize).min(tabs.len().saturating_sub(1));
        let explorer_active = explorer.is_some() && (tabs.is_empty() || self.explorer_active.ok().unwrap_or(false));
        Ok(Session { tabs, active, explorer, explorer_active })
    }
}

fn sanitize_tab(raw: Loose<Obj<RawTab>>) -> Option<TabState> {
    let raw = raw.ok()?.0;
    let root = sanitize_node(raw.root.ok()?.0, 0)?;
    let focused = (raw.focused.ok().unwrap_or(0) as usize).min(root.leaves().len() - 1);
    Some(TabState { root, focused, zoomed: raw.zoomed.ok().unwrap_or(false) })
}

const SIDES: [(Direction, &str); 4] = [(Direction::Left, "left"), (Direction::Right, "right"), (Direction::Up, "up"), (Direction::Down, "down")];

/// A pinned leaf's place, if both halves of it read well.
fn sanitize_place(side: Loose<String>, share: Loose<f64>) -> Option<(Direction, f32)> {
    let (name, share) = (side.ok()?, share.ok()? as f32);
    let side = SIDES.iter().find(|s| s.1 == name)?.0;
    (share > 0.0 && share < 1.0).then_some((side, share))
}

/// Deepest split tree accepted; a real window never gets near it.
const MAX_DEPTH: usize = 64;

fn sanitize_node(raw: RawNode, depth: usize) -> Option<PaneNode> {
    if depth > MAX_DEPTH {
        return None;
    }
    // A node with a `kind` key, of any value, is a leaf; that value must then be a known kind.
    if !matches!(raw.kind, Loose::Missing) {
        let kind = PaneKind::from_name(raw.kind.ok()?.as_str())?;
        let cwd = match raw.cwd {
            Loose::Missing | Loose::Null => None,
            Loose::Ok(c) => Some(PathBuf::from(c)).filter(|p| !p.as_os_str().is_empty()),
            Loose::Bad => return None,
        };
        let font_size = match raw.font_size {
            Loose::Missing | Loose::Null => None,
            Loose::Ok(f) => {
                let f = f as f32;
                f.is_finite().then(|| f.clamp(crate::config::FONT_MIN, crate::config::FONT_MAX))
            }
            Loose::Bad => return None,
        };
        let command = raw.command.ok().filter(|_| kind == PaneKind::Terminal).and_then(sanitize_command);
        let sticky = raw.sticky.ok().filter(|&s| s).map(|_| raw.pin.ok().and_then(|n| u32::try_from(n).ok()).unwrap_or(0));
        let place = sticky.and_then(|_| sanitize_place(raw.side, raw.share));
        // A note leaf names its file, a plain `.md` name in its folder: else it isn't restored.
        let note = if kind == PaneKind::Note { Some(raw.note.ok().filter(|f| note_file_ok(f))?) } else { None };
        // Its host, if the folder is on one: a bad one drops the leaf too, as a note pane on
        // the wrong machine would show another folder's notes.
        let note_host = match raw.note_host {
            _ if kind != PaneKind::Note => None,
            Loose::Missing | Loose::Null => None,
            Loose::Ok(h) => Some(sanitize_host(h.0)?),
            Loose::Bad => return None,
        };
        return Some(PaneNode::Leaf(PaneState { kind, cwd, font_size, command, sticky, place, note, note_host }));
    }
    let axis = match raw.axis.ok()?.as_str() {
        "horizontal" => Axis::Horizontal,
        "vertical" => Axis::Vertical,
        _ => return None,
    };
    let ratio = raw.ratio.ok()? as f32;
    if !ratio.is_finite() {
        return None;
    }
    let a = sanitize_node(raw.a.ok()?.0, depth + 1)?;
    let b = sanitize_node(raw.b.ok()?.0, depth + 1)?;
    Some(PaneNode::Split { axis, ratio: ratio.clamp(RATIO_MIN, RATIO_MAX), a: Box::new(a), b: Box::new(b) })
}

/// A saved host: a destination that is not empty and can't be taken for an `ssh` option, and
/// options without a line break.
fn sanitize_host(raw: RawHost) -> Option<crate::remote::SshTarget> {
    let destination = raw.destination.ok().filter(|d| !d.is_empty() && !d.starts_with('-') && !d.contains(['\n', '\r']))?;
    let opts = match raw.opts {
        Loose::Missing | Loose::Null => Vec::new(),
        Loose::Ok(o) => o.into_iter().map(Loose::ok).collect::<Option<Vec<String>>>()?,
        Loose::Bad => return None,
    };
    (!opts.iter().any(|o| o.contains(['\n', '\r']))).then_some(crate::remote::SshTarget { opts, destination })
}

/// Whether `file` can be a note's file name: one `.md` name in the notes folder.
fn note_file_ok(file: &str) -> bool {
    file.len() > ".md".len() && file.ends_with(".md") && !file.contains(['/', '\\']) && !file.starts_with('.')
}

/// A saved command: a non-empty array of strings within the size caps; anything else is
/// dropped (the pane still comes back, at its prompt).
fn sanitize_command(raw: Vec<Loose<String>>) -> Option<Vec<String>> {
    if raw.is_empty() || raw.len() > COMMAND_MAX_ARGS {
        return None;
    }
    let argv: Vec<String> = raw.into_iter().map(Loose::ok).collect::<Option<_>>()?;
    let bytes: usize = argv.iter().map(String::len).sum();
    (bytes <= COMMAND_MAX_BYTES && !argv[0].is_empty()).then_some(argv)
}

/// Where the session file lives, or `None` with no home directory.
pub fn path() -> Option<PathBuf> {
    Some(crate::platform::state_dir()?.join("session.json"))
}

/// The saved session; `None` if there is none or it can't be used (logged to stderr).
pub fn load() -> Option<Session> {
    load_from(&path()?)
}

fn load_from(path: &Path) -> Option<Session> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("nex: session: can't read {}: {e}", path.display());
            return None;
        }
    };
    match Session::from_json(&text) {
        Ok(s) => Some(s),
        Err(e) => {
            eprintln!("nex: session: ignoring {}: {e}", path.display());
            None
        }
    }
}

/// Writes the session atomically (temp file, then rename), creating the directory.
pub fn save(s: &Session) -> std::io::Result<()> {
    save_json(write_ticket(), &s.to_json()).map(|_| ())
}

/// The newest write ticket that reached the file (a save or a clear). Held while writing, so
/// writes from the autosave thread and the UI thread never interleave.
static WRITTEN: Mutex<u64> = Mutex::new(0);
/// The next write ticket.
static TICKETS: AtomicU64 = AtomicU64::new(1);

/// A number for a write about to be made: a write (or [`clear`]) that took a later ticket and
/// got to the file first wins, and this one is then skipped. Take it on the UI thread when
/// the snapshot is made, so the file always ends up with the newest snapshot even when the
/// write itself happens on another thread.
pub fn write_ticket() -> u64 {
    TICKETS.fetch_add(1, Ordering::Relaxed)
}

/// Writes `json` (a [`Session::to_json`]) as the session file, atomically, unless a write
/// with a later ticket already happened. `Ok(false)` when skipped.
pub fn save_json(ticket: u64, json: &str) -> std::io::Result<bool> {
    let path = path().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no home directory"))?;
    save_json_to(&path, ticket, json)
}

fn save_json_to(path: &Path, ticket: u64, json: &str) -> std::io::Result<bool> {
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if ticket < *written {
        return Ok(false);
    }
    *written = ticket;
    write_json_to(path, json).map(|()| true)
}

#[cfg(test)]
fn save_to(path: &Path, s: &Session) -> std::io::Result<()> {
    write_json_to(path, &s.to_json())
}

fn write_json_to(path: &Path, json: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Per-process name, so two writers never share (and tear) one temp file.
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let written = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        std::io::Write::write_all(&mut f, json.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// Held by the one nex window that owns the session file (restores, autosaves, clears it):
/// a lock on `session.json.lock` (see [`crate::platform::lock_file`]), released on drop.
pub struct Lock {
    _file: Option<crate::platform::FileLock>,
}

/// Takes the session lock; `None` if another nex holds it. If the lock file can't be opened
/// (no home, unwritable state dir) the lock is a no-op, as where the OS has no file locks.
pub fn try_lock() -> Option<Lock> {
    match path() {
        Some(p) => try_lock_at(&p),
        None => Some(Lock { _file: None }),
    }
}

fn try_lock_at(path: &Path) -> Option<Lock> {
    use crate::platform::LockFailed;
    let lock = path.with_extension("json.lock");
    match crate::platform::lock_file(&lock) {
        Ok(file) => Some(Lock { _file: Some(file) }),
        Err(LockFailed::Held) => None,
        Err(LockFailed::Open(e)) => {
            eprintln!("nex: session: can't open {}: {e}", lock.display());
            Some(Lock { _file: None })
        }
        Err(LockFailed::Lock(e)) => {
            eprintln!("nex: session: can't lock {}: {e}", lock.display());
            Some(Lock { _file: None })
        }
    }
}

/// Deletes the session file, so the next launch starts fresh.
/// Takes a write ticket, so an autosave still on its way doesn't write the file back.
pub fn clear() {
    let ticket = write_ticket();
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    *written = (*written).max(ticket);
    if let Some(path) = path() {
        clear_at(&path);
    }
}

fn clear_at(path: &Path) {
    if let Err(e) = std::fs::remove_file(path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("nex: session: can't remove {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests;
