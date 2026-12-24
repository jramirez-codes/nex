//! Notes in folders: how they're listed and named, moving them, and random changes.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::*;

/// Every file and folder under `dir`'s notes folder, as `a/b` paths, in order.
pub(super) fn tree(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, folder: &str, found: &mut Vec<String>) {
        for item in std::fs::read_dir(root.join(folder)).unwrap() {
            let item = item.unwrap();
            let file = join(folder, &item.file_name().to_string_lossy());
            found.push(file.clone());
            if item.file_type().unwrap().is_dir() {
                walk(root, &file, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(&notes_dir(dir), "", &mut found);
    found.sort();
    found
}

/// Write `text` by hand at `file` in the notes folder.
pub(super) fn by_hand(dir: &Path, file: &str, text: &str) -> PathBuf {
    let path = notes_dir(dir).join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path
}

pub(super) fn files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = list(dir).unwrap().into_iter().map(|n| n.file).collect();
    files.sort();
    files
}

pub(super) fn move_note(dir: &Path, note: &Note, to: &str) -> io::Result<Note> {
    move_if(dir, &note.file, &Identity::of(note), to)
}

#[test]
fn notes_in_folders_are_listed_by_path() {
    let dir = tmp("notes-nested");
    let deepest = ["d"; MAX_DEPTH].join("/");
    by_hand(&dir, "plans/q1/alpha.md", "no heading\n");
    by_hand(&dir, "plans/beta.md", "# Beta\n");
    by_hand(&dir, &format!("{deepest}/in.md"), "# In\n");
    by_hand(&dir, &format!("{deepest}/d/out.md"), "# Out\n");
    by_hand(&dir, ".obsidian/x.md", "# Hidden\n");
    by_hand(&dir, "folder.md/inside.md", "# Inside\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink(notes_dir(&dir).join("plans"), notes_dir(&dir).join("linked")).unwrap();
    let want = [format!("{deepest}/in.md"), "folder.md/inside.md".into(), "plans/beta.md".into(), "plans/q1/alpha.md".into()];
    assert_eq!(files(&dir), want);
    let titles: Vec<String> = list(&dir).unwrap().into_iter().filter(|n| n.file == "plans/q1/alpha.md").map(|n| n.title).collect();
    assert_eq!(titles, ["alpha"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn names_that_leave_the_folder_are_refused() {
    let dir = tmp("notes-bad-paths");
    create(&dir, "Kept", "", &agent(), now_ms()).unwrap();
    for bad in ["../x.md", "/x.md", "a//b.md", ".git/x.md", "a/../b.md", "a/./b.md"] {
        let kind = io::ErrorKind::InvalidInput;
        assert_eq!(read(&dir, bad).unwrap_err().kind(), kind, "{bad}");
        assert_eq!(save(&dir, bad, "# x", &Author::You, 1).unwrap_err().kind(), kind, "{bad}");
        assert_eq!(save_over(&dir, bad, "", "# x", &Author::You, 1).map(|_| ()).unwrap_err().kind(), kind, "{bad}");
        assert_eq!(delete(&dir, bad).unwrap_err().kind(), kind, "{bad}");
    }
    assert_eq!(files(&dir), ["kept.md"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_retitled_note_is_renamed_in_its_folder() {
    let dir = tmp("notes-folder-retitle");
    let made = create(&dir, "Alpha", "", &agent(), now_ms()).unwrap();
    move_note(&dir, &made, "plans").unwrap();
    let saved = save(&dir, "plans/alpha.md", "# Beta\n", &agent(), now_ms()).unwrap();
    assert_eq!(saved.file, "plans/beta.md");
    assert_eq!(files(&dir), ["plans/beta.md"]);
    assert!(tree(&dir).iter().all(|f| !f.ends_with(".tmp")), "{:?}", tree(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_move_keeps_the_note_and_removes_an_emptied_folder() {
    let dir = tmp("notes-move-keeps");
    let made = create(&dir, "Alpha", "body", &agent(), 1000).unwrap();
    let edited = save(&dir, &made.file, "# Alpha\n\nedited\n", &Author::You, now_ms()).unwrap();
    let inside = move_note(&dir, &edited, "a/b").unwrap();
    assert_eq!(inside.file, "a/b/alpha.md");
    let out = move_note(&dir, &inside, "c").unwrap();
    assert!(!notes_dir(&dir).join("a").exists(), "both emptied folders are gone");
    assert_eq!(read(&dir, &out.file).unwrap(), "# Alpha\n\nedited\n");
    let listed = list(&dir).unwrap().remove(0);
    for note in [&inside, &out, &listed] {
        assert_eq!(
            (&note.started_by, note.started_at, &note.edited_by, note.edited_at),
            (&edited.started_by, edited.started_at, &edited.edited_by, edited.edited_at)
        );
    }

    // Kept while another note is in it, then while any other file is.
    let other = create(&dir, "Other", "", &agent(), now_ms()).unwrap();
    move_note(&dir, &other, "c").unwrap();
    let top = move_note(&dir, &out, "").unwrap();
    assert!(notes_dir(&dir).join("c/other.md").is_file());
    delete(&dir, "c/other.md").unwrap();
    let back = move_note(&dir, &top, "c").unwrap();
    by_hand(&dir, "c/picture.png", "png");
    move_note(&dir, &back, "").unwrap();
    assert!(notes_dir(&dir).join("c/picture.png").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_move_never_overwrites() {
    let dir = tmp("notes-move-taken");
    let first = create(&dir, "Alpha", "first", &agent(), 1).unwrap();
    move_note(&dir, &first, "plans").unwrap();
    let second = create(&dir, "Alpha", "second", &agent(), 2).unwrap();
    let moved = move_note(&dir, &second, "plans").unwrap();
    assert_eq!(moved.file, "plans/alpha-2.md");
    assert!(read(&dir, "plans/alpha.md").unwrap().contains("first"));
    assert!(read(&dir, "plans/alpha-2.md").unwrap().contains("second"));

    // Into the folder it is in: nothing changes.
    let index = std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap();
    let before = tree(&dir);
    assert_eq!(move_note(&dir, &moved, "plans").unwrap(), moved);
    assert_eq!(tree(&dir), before);
    assert_eq!(std::fs::read_to_string(notes_dir(&dir).join(INDEX)).unwrap(), index);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_move_takes_the_folder_as_it_is_spelled() {
    let dir = tmp("notes-move-case");
    by_hand(&dir, "Plans/kept.md", "# Kept\n");
    let made = create(&dir, "Alpha", "", &agent(), 1).unwrap();
    assert_eq!(move_note(&dir, &made, "plans").unwrap().file, "Plans/alpha.md");

    by_hand(&dir, "taken", "a file");
    let other = create(&dir, "Other", "", &agent(), 2).unwrap();
    let before = tree(&dir);
    for to in ["taken", "taken/sub", "new/../x"] {
        assert_eq!(move_note(&dir, &other, to).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{to}");
    }
    assert_eq!(tree(&dir), before, "nothing moved or was made");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hand_written_note_moves_with_its_time() {
    let dir = tmp("notes-move-unrecorded");
    let path = by_hand(&dir, "ideas.md", "# Ideas\n");
    let old = UNIX_EPOCH + Duration::from_secs(1_000_000);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(old).unwrap();
    let seen = list(&dir).unwrap().remove(0);
    assert_eq!(seen.started_by, None);
    let moved = move_note(&dir, &seen, "plans").unwrap();
    assert_eq!(moved.file, "plans/ideas.md");
    let listed = list(&dir).unwrap().remove(0);
    assert_eq!((listed.edited_at, listed.started_at), (1_000_000_000, 1_000_000_000));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_move_follows_a_retitled_note() {
    let dir = tmp("notes-move-renamed");
    let made = create(&dir, "Alpha", "", &agent(), 1).unwrap();
    save(&dir, &made.file, "# Beta\n", &agent(), now_ms()).unwrap();
    // A new note took the old name.
    create(&dir, "Alpha", "", &agent(), 2).unwrap();
    assert_eq!(move_note(&dir, &made, "plans").unwrap().file, "plans/beta.md");
    assert_eq!(files(&dir), ["alpha.md", "plans/beta.md"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folder_names_are_cleaned() {
    assert_eq!(clean_folder(" Plans / Q1/").unwrap(), "Plans/Q1");
    assert_eq!(clean_folder("").unwrap(), "");
    assert_eq!(clean_folder("/").unwrap(), "");
    let deep = ["d"; MAX_DEPTH + 1].join("/");
    for bad in [".hidden", "a/../b", "a\\b", &deep] {
        assert_eq!(clean_folder(bad).unwrap_err().kind(), io::ErrorKind::InvalidInput, "{bad}");
    }
}

#[test]
fn a_retried_keyed_make_finds_the_moved_note() {
    let dir = tmp("notes-move-keyed");
    let made = create_keyed(&dir, "Alpha", "", &agent(), 1, Some("k-1")).unwrap();
    let moved = move_note(&dir, &made, "plans").unwrap();
    let again = create_keyed(&dir, "Alpha", "", &agent(), 2, Some("k-1")).unwrap();
    assert_eq!(again.file, moved.file);
    assert_eq!(files(&dir), ["plans/alpha.md"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_older_index_reads_and_folder_keys_survive() {
    let dir = tmp("notes-old-index");
    by_hand(&dir, "old.md", "# Old\n");
    let entry = r#"{"title":"Old","started_by":{"kind":"you"},"started_at":4000,"edited_by":{"kind":"you"},"edited_at":99999999999999}"#;
    by_hand(&dir, INDEX, &format!(r#"{{"version":1,"notes":{{"old.md":{entry}}}}}"#));
    let old = list(&dir).unwrap().remove(0);
    assert_eq!((old.started_by.clone(), old.started_at, old.edited_at), (Some(Author::You), 4000, 99999999999999));

    move_note(&dir, &old, "plans/q1").unwrap();
    let other = create(&dir, "Other", "", &agent(), 1).unwrap();
    save(&dir, &other.file, "# Other\n\nmore\n", &agent(), now_ms()).unwrap();
    assert_eq!(load_index(&dir).notes["plans/q1/old.md"].started_at, 4000);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A small LCG, so a failing seed can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}

const FOLDERS: [&str; 6] = ["", "plans", "Plans", "plans/q1", "work/deep/er", "Work"];
const TITLES: [&str; 4] = ["Alpha", "Beta", "Alpha 2", "Gamma"];

/// Each note's `(started_at, author)` and the text it should hold.
type Model = BTreeMap<(u64, String), String>;

fn key(note: &Note) -> (u64, String) {
    (note.started_at, format!("{:?}", note.started_by))
}

fn check(dir: &Path, model: &Model, at: &str) {
    let listed = list(dir).unwrap();
    let mut seen = Model::new();
    for note in &listed {
        assert!(seen.insert(key(note), read(dir, &note.file).unwrap()).is_none(), "{at}: {} listed twice", note.file);
    }
    assert_eq!(&seen, model, "{at}");
    for file in load_index(dir).notes.keys() {
        assert!(notes_dir(dir).join(file).is_file(), "{at}: the index keeps {file}");
    }
    for file in tree(dir) {
        let path = notes_dir(dir).join(&file);
        assert!(!file.ends_with(".tmp"), "{at}: {file} left behind");
        assert!(!path.is_dir() || std::fs::read_dir(&path).unwrap().next().is_some(), "{at}: {file} is empty");
    }
}

#[test]
fn random_changes_keep_every_note() {
    for seed in 0..40u64 {
        let dir = tmp("notes-random");
        std::fs::create_dir_all(notes_dir(&dir)).unwrap();
        let mut random = Random(seed);
        let mut model = Model::new();
        let base = now_ms();
        for step in 0..60u64 {
            let at = format!("seed {seed} step {step}");
            let now = base + step;
            let mut listed = list(&dir).unwrap();
            listed.sort_by(|a, b| a.file.cmp(&b.file));
            let op = if listed.is_empty() { 0 } else { random.below(5) };
            if op == 0 {
                let note = create(&dir, TITLES[random.below(TITLES.len())], &at, &agent(), now).expect(&at);
                model.insert(key(&note), read(&dir, &note.file).unwrap());
            } else {
                let note = listed.swap_remove(random.below(listed.len()));
                match op {
                    // A save with a new title (or by chance the same), then one keeping it.
                    1 | 2 => {
                        let title = if op == 1 { TITLES[random.below(TITLES.len())] } else { &note.title };
                        let text = format!("# {title}\n\n{at}\n");
                        save(&dir, &note.file, &text, &agent(), now).expect(&at);
                        model.insert(key(&note), text);
                    }
                    3 => {
                        move_note(&dir, &note, FOLDERS[random.below(FOLDERS.len())]).expect(&at);
                    }
                    _ => {
                        delete(&dir, &note.file).expect(&at);
                        model.remove(&key(&note));
                    }
                }
            }
            check(&dir, &model, &at);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
