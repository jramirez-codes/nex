//! The notes requests.

use std::io;

use nex_host::notes::{self, Author};

use super::*;

/// A folder to keep notes in, removed (with what's in it) when dropped.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("nex-host-serve-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn dir(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make(dir: &str, title: Option<&str>, text: &str) -> Request {
    Request::NoteMake { dir: dir.into(), title: title.map(String::from), text: text.into(), key: None }
}

fn read(dir: &str, file: &str) -> Request {
    Request::NoteRead { dir: dir.into(), file: file.into() }
}

fn save(dir: &str, file: &str, base: &str, text: &str) -> Request {
    Request::NoteSave { dir: dir.into(), file: file.into(), base: base.into(), text: text.into() }
}

#[test]
fn notes_are_made_listed_read_and_saved() {
    let state = state();
    let folder = Scratch::new("round-trip");
    let (dir, missing) = (folder.dir(), format!("{}/nowhere", folder.dir()));

    let made = answer(&state, make(&dir, Some("Plan"), "- [ ] one\n"));
    assert!(made.ok, "{made:?}");
    let note = made.note.unwrap();
    assert_eq!((note.file.as_str(), note.title.as_str(), note.started_by.clone()), ("plan.md", "Plan", Some(Author::You)));
    assert_eq!(made.text.as_deref(), Some("# Plan\n\n- [ ] one\n"));

    let listed = answer(&state, Request::NoteList { dirs: vec![dir.clone(), missing.clone()] });
    let folders = listed.folders.unwrap();
    assert_eq!(folders.iter().map(|f| f.dir.as_str()).collect::<Vec<_>>(), [dir.as_str(), missing.as_str()]);
    assert_eq!((folders[0].notes.clone(), folders[0].error.clone()), (vec![note.clone()], None));
    assert_eq!((folders[1].notes.len(), folders[1].error.clone()), (0, None), "no notes folder: no notes, no error");

    let read_back = answer(&state, read(&dir, "plan.md"));
    assert!(read_back.ok);
    assert_eq!((read_back.text.as_deref(), read_back.note.as_ref()), (made.text.as_deref(), Some(&note)));
    let base = read_back.text.unwrap();

    let renamed = answer(&state, save(&dir, "plan.md", &base, "# Roadmap\n\n- [x] one\n"));
    assert!(renamed.ok && !renamed.changed && renamed.text.is_none(), "{renamed:?}");
    let moved = renamed.note.unwrap();
    assert_eq!((moved.file.as_str(), moved.title.as_str(), (moved.checked, moved.boxes)), ("roadmap.md", "Roadmap", (1, 1)));
    assert_eq!(moved.edited_by, Some(Author::You));

    // `base` is what the file held before that save: someone else changed it since.
    let stale = answer(&state, save(&dir, "roadmap.md", &base, "# Mine\n"));
    assert!(stale.ok && stale.changed, "{stale:?}");
    assert_eq!(stale.text.as_deref(), Some("# Roadmap\n\n- [x] one\n"));
    assert_eq!(stale.note.unwrap().file, "roadmap.md");
    let still = answer(&state, read(&dir, "roadmap.md"));
    assert_eq!(still.text.as_deref(), Some("# Roadmap\n\n- [x] one\n"), "the stale save wrote nothing");
}

#[test]
fn a_note_is_deleted() {
    let state = state();
    let folder = Scratch::new("delete");
    let dir = folder.dir();
    let made = answer(&state, make(&dir, Some("Plan"), ""));
    assert!(made.ok, "{made:?}");
    let delete = || Request::NoteDelete { dir: dir.clone(), file: "plan.md".into(), identity: None };
    let note = made.note.expect("made");
    let other = notes::Identity { started_at: note.started_at + 1, started_by: note.started_by.clone() };
    let refused = answer(&state, Request::NoteDelete { dir: dir.clone(), file: "plan.md".into(), identity: Some(other) });
    assert!(refused.error.as_deref().is_some_and(|e| e.starts_with(nex_host::proto::NO_SUCH_NOTE)), "{refused:?}");

    let deleted = answer(&state, delete());
    assert!(deleted.ok, "{deleted:?}");
    let listed = answer(&state, Request::NoteList { dirs: vec![dir.clone()] }).folders.unwrap();
    assert!(listed[0].notes.is_empty());

    let again = answer(&state, delete());
    assert!(!again.ok);
    assert!(again.error.as_deref().is_some_and(|e| e.starts_with(nex_host::proto::NO_SUCH_NOTE)), "{again:?}");
}

#[test]
fn a_note_is_moved_into_a_folder() {
    let state = state();
    let folder = Scratch::new("move");
    let dir = folder.dir();
    let made = answer(&state, make(&dir, Some("Plan"), ""));
    assert!(made.ok, "{made:?}");
    let identity = notes::Identity::of(&made.note.expect("made"));
    let move_to = |file: &str, to: &str, identity: &notes::Identity| Request::NoteMove {
        dir: dir.clone(),
        file: file.into(),
        folder: to.into(),
        identity: identity.clone(),
    };

    let moved = answer(&state, move_to("plan.md", "Plans", &identity));
    assert!(moved.ok, "{moved:?}");
    assert_eq!(moved.note.expect("moved").file, "Plans/plan.md");
    let listed = answer(&state, Request::NoteList { dirs: vec![dir.clone()] }).folders.unwrap();
    assert_eq!(listed[0].notes.iter().map(|n| n.file.as_str()).collect::<Vec<_>>(), ["Plans/plan.md"]);
    let got = answer(&state, read(&dir, "Plans/plan.md"));
    assert_eq!(got.text.as_deref(), Some("# Plan\n"), "{got:?}");
    let saved = answer(&state, save(&dir, "Plans/plan.md", "# Plan\n", "# Plan\n\nmore\n"));
    assert!(saved.ok, "{saved:?}");
    assert_eq!(saved.note.expect("saved").file, "Plans/plan.md");

    let other = notes::Identity { started_at: identity.started_at + 1, started_by: identity.started_by.clone() };
    let refused = answer(&state, move_to("Plans/plan.md", "", &other));
    assert!(refused.error.as_deref().is_some_and(|e| e.starts_with(nex_host::proto::NO_SUCH_NOTE)), "{refused:?}");
    let outside = answer(&state, move_to("Plans/plan.md", "../out", &identity));
    assert!(!outside.ok && outside.error.is_some(), "{outside:?}");
    assert!(folder.0.join(".nex/notes/Plans/plan.md").is_file(), "nothing moved");
    assert!(!folder.0.join(".nex/out").exists() && !folder.0.join("out").exists());
}

#[test]
fn a_missing_note_is_no_such_note() {
    let state = state();
    let folder = Scratch::new("missing");
    let dir = folder.dir();
    answer(&state, make(&dir, Some("Plan"), "x"));
    for request in [read(&dir, "gone.md"), save(&dir, "gone.md", "a", "b")] {
        let r = answer(&state, request);
        assert!(!r.ok);
        assert!(r.error.as_deref().is_some_and(|e| e.starts_with(proto::NO_SUCH_NOTE)), "{r:?}");
        assert_eq!(proto::note_error(r.error.as_deref().unwrap()).kind(), io::ErrorKind::NotFound);
    }
}

#[test]
fn a_folder_that_cant_be_listed_says_why() {
    let state = state();
    let folder = Scratch::new("unlistable");
    // A file where the notes folder should be.
    std::fs::create_dir_all(folder.0.join(".nex")).unwrap();
    std::fs::write(folder.0.join(".nex/notes"), "not a folder").unwrap();
    let ok = Scratch::new("listable");
    let listed = answer(&state, Request::NoteList { dirs: vec![folder.dir(), ok.dir()] }).folders.unwrap();
    assert!(listed[0].notes.is_empty() && listed[0].error.is_some(), "{listed:?}");
    assert_eq!((listed[1].notes.len(), listed[1].error.clone()), (0, None), "the others are still answered");
}

#[test]
fn a_make_with_the_same_key_twice_answers_the_same_file() {
    let state = state();
    let folder = Scratch::new("keyed");
    let dir = folder.dir();
    let keyed = |title: Option<&str>, text: &str, key: &str| Request::NoteMake {
        dir: dir.clone(),
        title: title.map(String::from),
        text: text.into(),
        key: Some(key.into()),
    };
    let one = answer(&state, keyed(Some("Untitled"), "", "k1")).note.unwrap();
    let again = answer(&state, keyed(Some("Untitled"), "", "k1")).note.unwrap();
    assert_eq!(one.file, again.file);
    let other = answer(&state, keyed(Some("Untitled"), "", "k2")).note.unwrap();
    assert_ne!(one.file, other.file);
    let whole = answer(&state, keyed(None, "# Kept\n", "k3")).note.unwrap();
    assert_eq!(whole.file, answer(&state, keyed(None, "# Kept\n", "k3")).note.unwrap().file);
}

#[test]
fn a_note_made_without_a_title_keeps_its_text() {
    let state = state();
    let folder = Scratch::new("untitled");
    let dir = folder.dir();
    let text = "intro\n\n# Found Later\n\n- [ ] a\r\n";
    let made = answer(&state, make(&dir, None, text));
    assert!(made.ok, "{made:?}");
    let note = made.note.unwrap();
    assert_eq!((note.file.as_str(), note.title.as_str()), ("found-later.md", "Found Later"));
    assert_eq!(made.text.as_deref(), Some(text));
    assert_eq!(answer(&state, read(&dir, &note.file)).text.as_deref(), Some(text));
}

#[test]
fn an_agents_edit_is_fresh_until_seen() {
    let state = state();
    let folder = Scratch::new("fresh");
    let dir = folder.dir();
    assert!(answer(&state, make(&dir, Some("Plan"), "one\n")).ok);
    let by = Author::Agent { name: "builder".into(), cli: None };
    notes::save(&folder.0, "plan.md", "# Plan\n\none\ntwo\n", &by, nex_host::util::now_ms()).unwrap();

    let lines = answer(&state, read(&dir, "plan.md")).note.unwrap().fresh;
    assert_eq!(lines.iter().map(|l| (l.line, l.hash)).collect::<Vec<_>>(), [(3, notes::line_hash("two"))]);
    let seen = answer(&state, Request::NoteSeen { dir: dir.clone(), ids: vec![lines[0].id] });
    assert!(seen.ok, "{seen:?}");
    assert!(answer(&state, read(&dir, "plan.md")).note.unwrap().fresh.is_empty());
}
