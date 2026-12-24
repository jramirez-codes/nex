//! Moving a note to another folder: the dialog, and the open pane going with the note.

use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, Pos2, Shape};
use nex_host::notes::{self, Author, Note};
use nex_host::proto::Response;
use nex_host::util::now_ms;

use super::*;
use crate::app::workspace::panes::note_move::Pick;
use crate::project_notes::store::Host;
use crate::remote::SshTarget;

/// `Move` on the row of `file` in the local folder `dir`.
pub(super) fn ask_move(h: &mut TestApp, agents: u64, dir: &std::path::Path, file: &str) {
    let request = crate::agents::Request::MoveNote {
        folder: Folder::local(dir.to_path_buf()),
        file: file.into(),
        title: "Plan".into(),
        identity: identity(dir, file),
    };
    ask(h, agents, request);
}

/// Type `name` in the dialog's field and press Enter.
pub(super) fn name_folder(h: &mut TestApp, name: &str) {
    assert!(h.app.note_move.asking(), "the dialog is up");
    h.frame(vec![Event::Text(name.into())]);
    key(h, Key::Enter, Modifiers::NONE);
}

/// Where a text reading `what` is drawn.
pub(super) fn drawn_at(h: &mut TestApp, what: &str) -> Pos2 {
    fn find(shape: &Shape, what: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text() == what => Some(t.visual_bounding_rect().center()),
            Shape::Vec(shapes) => shapes.iter().find_map(|s| find(s, what)),
            _ => None,
        }
    }
    h.frames(3);
    let out = h.frame(Vec::new());
    out.shapes.iter().find_map(|s| find(&s.shape, what)).unwrap_or_else(|| panic!("{what} isn't drawn"))
}

/// The folder's notes, by file name.
pub(super) fn files(dir: &TempDir) -> Vec<String> {
    let mut files: Vec<String> = notes::list(dir.path()).unwrap().into_iter().map(|n| n.file).collect();
    files.sort();
    files
}

pub(super) fn text_of(dir: &TempDir, file: &str) -> String {
    std::fs::read_to_string(notes::notes_dir(dir.path()).join(file)).unwrap_or_default()
}

fn toast(h: &TestApp) -> String {
    h.app.chrome.toast.as_ref().map(|t| t.text().to_string()).unwrap_or_default()
}

/// The folder's lock, which holds a move back.
pub(super) fn hold_lock(dir: &std::path::Path) -> std::fs::File {
    let path = notes::notes_dir(dir).join(".lock");
    let file = std::fs::File::options().write(true).create(true).truncate(false).open(path).unwrap();
    assert!(nex_host::sys::try_lock(&file));
    file
}

/// Until no move is left and pane `id` has nothing to write.
fn until_moved(h: &mut TestApp, id: u64) {
    until(h, "the move and the save after it", |h| {
        let pane = h.app.panes.note(id).unwrap();
        !h.app.note_move.busy() && !pane.unsaved() && pane.settled()
    });
}

#[test]
fn a_typed_folder_moves_the_note_and_no_key_reaches_the_pane() {
    let (mut h, dir, file, agents) = window();
    let id = h.open_note(agents, dir.path(), file.clone());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    let text = h.app.panes.note(id).unwrap().text();
    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, " Plans / Q1/");
    assert!(!h.app.note_move.asking(), "the dialog is gone");
    let moved = format!("Plans/Q1/{file}");
    until(&mut h, "the move", |h| !h.app.note_move.busy());
    assert_eq!(files(&dir), std::slice::from_ref(&moved));
    let listed = h.app.project_notes.notes(&Folder::local(dir.path().to_path_buf())).unwrap();
    assert!(listed.iter().any(|n| n.file == moved), "{listed:?}");
    assert_eq!(h.app.panes.note(id).unwrap().file(), moved);
    assert_eq!(h.app.panes.note(id).unwrap().text(), text, "nothing was typed into it");
    let session = h.app.snapshot_session().unwrap().to_json();
    assert!(session.contains(&moved), "{session}");
}

#[test]
fn a_click_on_a_folder_or_the_top_picks_it_and_move_moves_the_note_there() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let other = notes::create(dir.path(), "Other", "x\n", &Author::You, now_ms()).map(|n| n.file).unwrap();
    notes::move_if(dir.path(), &other, &identity(dir.path(), &other), "ideas").unwrap();

    for (from, row, to) in [(file.clone(), "ideas", format!("ideas/{file}")), (format!("ideas/{file}"), "Notes (no folder)", file.clone())] {
        h.app.project_notes.set(folder.clone(), notes::list(dir.path()).unwrap());
        ask_move(&mut h, agents, dir.path(), &from);
        let at = drawn_at(&mut h, row);
        h.click(at);
        h.frames(2);
        assert!(h.app.note_move.asking(), "the dialog stays");
        assert_eq!(h.app.note_move.picked(), Some(Pick::Folder(notes::split(&to).0.into())));
        assert!(!h.app.note_move.busy() && files(&dir).contains(&from), "nothing moved");
        let go = drawn_at(&mut h, "Move");
        h.click(go);
        until(&mut h, "the move", |h| !h.app.note_move.asking() && !h.app.note_move.busy());
        assert!(files(&dir).contains(&to), "{:?}", files(&dir));
    }
}

#[test]
fn escape_and_an_unusable_name_move_nothing() {
    let (mut h, dir, file, agents) = window();
    ask_move(&mut h, agents, dir.path(), &file);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(!h.app.note_move.asking());

    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, "../x");
    assert!(h.app.note_move.asking(), "the dialog stays");
    drawn_at(&mut h, "A folder's name can't start with a dot");
    settle_jobs(&mut h);
    assert_eq!(files(&dir), [file]);
}

#[test]
fn unsaved_typing_goes_with_the_note_also_when_it_retitles_it() {
    for retitle in [false, true] {
        let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
        if retitle {
            let pane = h.app.panes.note_mut(id).unwrap();
            pane.select_all();
            pane.insert_text("# Renamed\ntyped just before the delete\n");
        }
        ask_move(&mut h, agents, dir.path(), &file);
        name_folder(&mut h, "plans");
        until_moved(&mut h, id);
        settle_jobs(&mut h);
        let now = h.app.panes.note(id).unwrap().file().to_string();
        assert_eq!(files(&dir), std::slice::from_ref(&now), "exactly one note");
        assert!(now.starts_with("plans/"), "{now}");
        assert_eq!(now.contains("renamed"), retitle, "{now}");
        assert!(text_of(&dir, &now).contains("typed just before the delete"));
        assert!(note_files(&dir).is_empty(), "none remade at the old place: {:?}", note_files(&dir));
    }
}

#[test]
fn a_note_written_by_hand_moves_with_its_typing() {
    let (mut h, dir, _file, agents) = window();
    std::fs::write(notes::notes_dir(dir.path()).join("hand.md"), "# Hand\nwritten\n").unwrap();
    let id = h.open_note(agents, dir.path(), "hand.md".into());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    h.app.panes.note_mut(id).unwrap().insert_text("typed ");
    ask_move(&mut h, agents, dir.path(), "hand.md");
    name_folder(&mut h, "plans");
    until_moved(&mut h, id);
    assert_eq!(h.app.panes.note(id).unwrap().file(), "plans/hand.md");
    assert!(text_of(&dir, "plans/hand.md").contains("typed "));
    assert!(!notes::notes_dir(dir.path()).join("hand.md").exists());
    assert_eq!(files(&dir).len(), 2);
}

#[test]
fn typing_while_the_move_waits_is_kept_and_a_second_move_is_refused() {
    let (mut h, dir, file, agents, id) = open_with_unsaved_typing();
    until(&mut h, "the first save", |h| !h.app.panes.note(id).unwrap().unsaved());
    let held = hold_lock(dir.path());
    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, "plans");
    h.app.panes.note_mut(id).unwrap().insert_text("typed during the move ");
    ask_move(&mut h, agents, dir.path(), &file);
    assert!(!h.app.note_move.asking());
    assert!(toast(&h).contains("still being moved"), "{}", toast(&h));
    std::thread::sleep(Duration::from_millis(700));
    settle_jobs(&mut h);
    assert!(!text_of(&dir, &file).contains("typed during the move"), "no save while it moves");
    drop(held);
    until_moved(&mut h, id);
    let moved = format!("plans/{file}");
    assert!(text_of(&dir, &moved).contains("typed during the move"));
    assert_eq!(files(&dir), [moved]);
}

#[test]
fn a_failed_move_is_said_and_the_pane_saves_again() {
    let (mut h, dir, file, agents) = window();
    let id = h.open_note(agents, dir.path(), file.clone());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    ask_move(&mut h, agents, dir.path(), &file);
    notes::delete(dir.path(), &file).unwrap();
    name_folder(&mut h, "plans");
    until(&mut h, "the toast", |h| toast(h).contains("renamed or is already gone"));
    h.app.panes.note_mut(id).unwrap().insert_text("typed after ");
    until(&mut h, "the save", |_| notes::list(dir.path()).unwrap().iter().any(|n| text_of(&dir, &n.file).contains("typed after")));
}

#[test]
fn a_hosts_note_is_moved_through_its_host_and_its_errors_are_said() {
    let ssh = crate::project_notes::store::fake_ssh::FakeSsh::new("move", FAKE_SSH);
    let (mut h, _dir, _file, agents) = window();
    let target = SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    let folder = Folder::remote(Host { target, direct: None }, std::path::PathBuf::from("/home/user/project"));
    std::fs::write(ssh.root.join("list"), listing("/home/user/project", vec![remote_note("plan.md")])).unwrap();
    let reply = |r: &Response| std::fs::write(&ssh.answer, format!("{}\n", serde_json::to_string(r).unwrap())).unwrap();
    let go = |h: &mut TestApp| {
        let identity = Identity::of(&remote_note("plan.md"));
        let request = crate::agents::Request::MoveNote { folder: folder.clone(), file: "plan.md".into(), title: "Plan".into(), identity };
        ask(h, agents, request);
        name_folder(h, "plans");
        until(h, "the answer", |h| !h.app.note_move.busy());
    };

    let moved = Note { file: "plans/plan.md".into(), ..remote_note("plan.md") };
    reply(&Response { ok: true, note: Some(moved), ..Response::default() });
    go(&mut h);
    let sent = std::fs::read_to_string(&ssh.log).unwrap();
    assert!(sent.contains("note_move") && sent.contains("\"folder\":\"plans\""), "{sent}");
    assert!(h.app.chrome.toast.is_none(), "it worked: {}", toast(&h));

    reply(&Response::error("bad request: unknown op"));
    go(&mut h);
    let said = toast(&h);
    assert!(said.contains("too old") && said.contains("example-host"), "{said}");

    reply(&Response::error("plans isn't a folder"));
    go(&mut h);
    assert_eq!(toast(&h), "Couldn't move the note: plans isn't a folder");
}

#[test]
fn a_background_note_nothing_recorded_that_changed_on_disk_still_moves() {
    let (mut h, dir, _file, agents) = window();
    let path = notes::notes_dir(dir.path()).join("hand.md");
    std::fs::write(&path, "# Hand\nwritten\n").unwrap();
    let id = h.open_note(agents, dir.path(), "hand.md".into());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    // Its tab goes to the background, and something else writes the file.
    h.app.focus_pane(agents);
    h.frames(2);
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&path, "# Hand\nrewritten elsewhere\n").unwrap();
    ask_move(&mut h, agents, dir.path(), "hand.md");
    name_folder(&mut h, "plans");
    until(&mut h, "the move", |h| !h.app.note_move.busy());
    assert!(text_of(&dir, "plans/hand.md").contains("rewritten elsewhere"), "{}", toast(&h));
}

#[test]
fn a_note_nothing_recorded_saved_while_the_dialog_is_up_still_moves() {
    let (mut h, dir, _file, agents) = window();
    std::fs::write(notes::notes_dir(dir.path()).join("hand.md"), "# Hand\nwritten\n").unwrap();
    let id = h.open_note(agents, dir.path(), "hand.md".into());
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    h.app.panes.note_mut(id).unwrap().insert_text("typed ");
    ask_move(&mut h, agents, dir.path(), "hand.md");
    until(&mut h, "the save", |h| !h.app.panes.note(id).unwrap().unsaved());
    name_folder(&mut h, "plans");
    until_moved(&mut h, id);
    assert!(text_of(&dir, "plans/hand.md").contains("typed "), "{}", toast(&h));
}

#[test]
fn a_name_of_nothing_is_refused_and_an_unpickable_folder_is_not_offered() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, " / ");
    assert!(h.app.note_move.asking(), "the dialog stays");
    drawn_at(&mut h, "Type a folder's name");
    key(&mut h, Key::Escape, Modifiers::NONE);

    let odd = |file: &str| Note { file: file.into(), ..remote_note(file) };
    h.app.project_notes.set(folder, vec![odd(" spaced/a.md"), odd("back\\slash/b.md"), odd("fine/c.md")]);
    ask_move(&mut h, agents, dir.path(), &file);
    drawn_at(&mut h, "fine");
    let out = h.frame(Vec::new());
    let shown = format!("{:?}", out.shapes);
    assert!(!shown.contains("spaced") && !shown.contains("slash"), "offered");
}

#[test]
fn a_long_folder_path_keeps_its_last_folder_in_sight() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let long = format!("{0}/{0}/{0}/{0}/2026/Drafts/a.md", "a-rather-long-folder");
    h.app.project_notes.set(folder, vec![Note { file: long.clone(), ..remote_note(&long) }]);
    ask_move(&mut h, agents, dir.path(), &file);
    drawn_at(&mut h, "a-rather-long-folder / \u{2026} / 2026 / Drafts");
}

/// Every text drawn that ends in `end`.
fn drawn_ending(h: &mut TestApp, end: &str) -> Vec<String> {
    fn add(shape: &Shape, end: &str, found: &mut Vec<String>) {
        match shape {
            Shape::Text(t) if t.galley.text().ends_with(end) => found.push(t.galley.text().to_string()),
            Shape::Vec(shapes) => shapes.iter().for_each(|s| add(s, end, found)),
            _ => {}
        }
    }
    h.frames(3);
    let mut found = Vec::new();
    h.frame(Vec::new()).shapes.iter().for_each(|s| add(&s.shape, end, &mut found));
    found
}

#[test]
fn long_folder_paths_with_one_ending_are_told_apart() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let client = |side: &str| format!("a-client-with-quite-a-long-name-in-the-{side}/2026/Drafts/a.md");
    let notes = ["north", "south"].map(|side| Note { file: client(side), ..remote_note(&client(side)) });
    h.app.project_notes.set(folder, notes.to_vec());
    ask_move(&mut h, agents, dir.path(), &file);
    let rows = drawn_ending(&mut h, "Drafts");
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows[0].contains("north /") && rows[1].contains("south /"), "{rows:?}");
}

#[test]
fn a_last_folder_too_long_keeps_the_mark_of_what_is_cut() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let long = format!("plans/{}", "drafts-".repeat(12));
    let note = format!("{long}/a.md");
    h.app.project_notes.set(folder, vec![Note { file: note.clone(), ..remote_note(&note) }]);
    ask_move(&mut h, agents, dir.path(), &file);
    drawn_at(&mut h, &format!("\u{2026} / {}", "drafts-".repeat(12)));
}

#[test]
fn the_field_has_the_keyboard_unless_typing_is_on_screen() {
    for (sidebar, on_screen) in [(false, false), (true, false), (true, true), (false, true)] {
        let (mut h, dir, file, agents) = window();
        h.app.cfg.tab_bar = if sidebar { crate::config::TabBar::Sidebar } else { crate::config::TabBar::Top };
        h.app.chrome.soft_keyboard = on_screen;
        h.frames(2);
        ask_move(&mut h, agents, dir.path(), &file);
        h.frames(2);
        name_folder(&mut h, "plans");
        // Without the keyboard nothing is typed, so Enter has no name to move to.
        assert_eq!(h.app.note_move.asking(), on_screen, "sidebar {sidebar}, on screen {on_screen}");
        if on_screen {
            let field = drawn_at(&mut h, "New folder");
            h.click(field);
            name_folder(&mut h, "plans");
        }
        until(&mut h, "the move", |h| !h.app.note_move.asking() && !h.app.note_move.busy());
        assert_eq!(files(&dir), [format!("plans/{file}")]);
    }
}

#[test]
fn what_the_on_screen_keyboard_types_late_is_dropped_for_a_moment() {
    let (mut h, dir, file, agents) = window();
    assert!(!h.app.note_move.dropping());
    ask_move(&mut h, agents, dir.path(), &file);
    assert!(!h.app.note_move.dropping(), "the dialog takes it");
    key(&mut h, Key::Escape, Modifiers::NONE);
    h.frames(3);
    assert!(h.app.note_move.dropping());
    std::thread::sleep(Duration::from_millis(550));
    assert!(!h.app.note_move.dropping(), "typing goes on in the pane");
}

#[test]
fn a_note_being_moved_is_not_opened() {
    let (mut h, dir, file, agents) = window();
    let folder = Folder::local(dir.path().to_path_buf());
    let held = hold_lock(dir.path());
    ask_move(&mut h, agents, dir.path(), &file);
    name_folder(&mut h, "plans");
    let open = |file: &str| crate::agents::Request::OpenNote { folder: folder.clone(), file: file.into() };
    ask(&mut h, agents, open(&file));
    h.frames(2);
    assert_eq!(h.app.panes.notes().count(), 0, "no pane on the old file");
    assert!(toast(&h).contains("still being moved"), "{}", toast(&h));
    drop(held);
    until(&mut h, "the move", |h| !h.app.note_move.busy());
    ask(&mut h, agents, open(&format!("plans/{file}")));
    h.frames(2);
    assert_eq!(h.app.panes.notes().count(), 1);
}

#[test]
fn text_typed_as_the_dialog_closes_stays_out_of_the_pane() {
    for close in [Key::Escape, Key::Enter] {
        let (mut h, dir, file, agents) = window();
        let id = h.open_note(agents, dir.path(), file.clone());
        until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
        let before = h.app.panes.note(id).unwrap().text();
        ask_move(&mut h, agents, dir.path(), &file);
        let press = Event::Key { key: close, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        h.frame(vec![Event::Text("plans".into()), press, Event::Text("stray".into())]);
        settle_jobs(&mut h);
        assert_eq!(h.app.panes.note(id).unwrap().text(), before, "{close:?}");
    }
}

#[test]
fn any_order_of_typing_retitling_and_moving_leaves_one_note() {
    // Most of a run is waiting for saves to be due, so a few run at once.
    std::thread::scope(|scope| {
        for first in 0..4u64 {
            scope.spawn(move || (first..12).step_by(4).for_each(random_run));
        }
    });
}

fn random_run(seed: u64) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut below = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % n
    };
    let (mut h, dir, file, agents) = window();
    let id = h.open_note(agents, dir.path(), file);
    until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
    let mut words = Vec::new();
    for step in 0..25 {
        match below(4) {
            0 => {
                let word = format!("w{step}. ");
                h.app.panes.note_mut(id).unwrap().insert_text(&word);
                words.push(word);
            }
            1 => {
                words.clear();
                let pane = h.app.panes.note_mut(id).unwrap();
                pane.select_all();
                pane.insert_text(&format!("# Title {}\nstep {step}\n", below(3)));
            }
            2 => {
                // A save may rename the note between the listing and the ask.
                if let Some(note) = notes::list(dir.path()).unwrap().first() {
                    let folder = Folder::local(dir.path().to_path_buf());
                    let (file, identity) = (note.file.clone(), Identity::of(note));
                    ask(&mut h, agents, crate::agents::Request::MoveNote { folder, file, title: "T".into(), identity });
                    if h.app.note_move.asking() {
                        match ["", "a", "a/b", "c"][below(4) as usize] {
                            "" => pick_top(&mut h),
                            name => name_folder(&mut h, name),
                        }
                    }
                }
            }
            _ => {}
        }
        // Now and then long enough for a save to be due.
        let pause = if below(24) == 0 { 650 } else { below(20) };
        let end = Instant::now() + Duration::from_millis(pause);
        while Instant::now() < end {
            h.frames(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    until_moved(&mut h, id);
    settle_jobs(&mut h);
    until_moved(&mut h, id);
    let pane = h.app.panes.note(id).unwrap();
    let (now, text) = (pane.file().to_string(), pane.text());
    assert_eq!(files(&dir), std::slice::from_ref(&now), "seed {seed}");
    assert_eq!(text_of(&dir, &now), text, "seed {seed}");
    for word in words {
        assert!(text.contains(&word), "seed {seed}: {word} is gone from {text:?}");
    }
}

/// Pick the top in the dialog, or leave it when the note is there already.
fn pick_top(h: &mut TestApp) {
    let at = drawn_at(h, "Notes (no folder)");
    h.click(at);
    key(h, Key::Enter, Modifiers::NONE);
    if h.app.note_move.asking() {
        key(h, Key::Escape, Modifiers::NONE);
    }
}

#[test]
fn any_order_with_the_pane_closing_keeps_every_word() {
    for seed in 0..8u64 {
        closing_run(seed);
    }
}

/// Type, move, and close the pane at once or a little later, sometimes with the folder
/// locked, then open the note again.
fn closing_run(seed: u64) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut below = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) % n
    };
    let (mut h, dir, mut file, agents) = window();
    let mut words = Vec::new();
    for round in 0..3 {
        let id = h.open_note(agents, dir.path(), file.clone());
        until(&mut h, "the note's text", |h| !h.app.panes.note(id).unwrap().text().is_empty());
        let word = format!("w{round}a. ");
        h.app.panes.note_mut(id).unwrap().insert_text(&word);
        words.push(word);
        let held = (below(2) == 0).then(|| hold_lock(dir.path()));
        if below(2) == 0 {
            std::thread::sleep(Duration::from_millis(650));
            h.frames(1);
        }
        ask_move(&mut h, agents, dir.path(), &file);
        let at = notes::split(&file).0;
        name_folder(&mut h, if at == "a" { "b" } else { "a" });
        let word = format!("w{round}b. ");
        h.app.panes.note_mut(id).unwrap().insert_text(&word);
        words.push(word);
        h.frames(below(3) as usize);
        let ctx = h.ctx.clone();
        // Freed from another thread: a close before the move is sent writes on this one.
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        h.app.close_pane(&ctx, id);
        h.frames(2);
        release.join().unwrap();
        until(&mut h, "the move", |h| !h.app.note_move.busy());
        crate::project_notes::pane::finish_closes(Duration::from_secs(10));
        settle_jobs(&mut h);
        let now = files(&dir);
        assert_eq!(now.len(), 1, "seed {seed} round {round}: {now:?}");
        file = now[0].clone();
        let text = text_of(&dir, &file);
        for word in &words {
            assert!(text.contains(word), "seed {seed} round {round}: {word} is gone from {text:?}");
        }
    }
}
