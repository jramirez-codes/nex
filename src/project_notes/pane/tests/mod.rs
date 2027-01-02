//! Tests of the notes pane: `layout` (where things go), `load` (getting the text in), `save`,
//! `merge` (changes made outside), `close`, `close_merge`, `delete`, `identity` (which note a pane shows), `moving` (to another folder), `seen`
//! (an agent's lines, highlighted until they're read) and `moved_lines` (the same for lines it moved).
//! The fixtures they share are here.

mod close;
mod close_merge;
mod delete;
mod identity;
mod layout;
mod load;
mod merge;
mod moved_lines;
mod moving;
mod save;
mod seen;

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Key, Modifiers, Pos2, Rect, Vec2};
use nex_host::notes::{self, Saved};
use nex_host::util::now_ms;

use crate::project_notes::pane::close::{CLOSES, Close, spawn_close, spawn_report};
use crate::project_notes::pane::copies::write_copy;
use crate::project_notes::pane::load::Reread;
use crate::project_notes::pane::paint::column;
use crate::project_notes::pane::save::{Done, RETRY_AFTER, SAVE_AFTER, save_job};
use crate::project_notes::pane::{NotePane, finish_closes, take_close_reports, wait_closes};
use crate::project_notes::store::{self, Folder, Identity};
use crate::project_notes::{Author, Note};

/// Poll `pane` until `done` holds, sleeping a little between polls.
fn wait(ctx: &egui::Context, pane: &mut NotePane, done: impl Fn(&NotePane) -> bool) -> Vec<(String, Note)> {
    let mut puts = Vec::new();
    for _ in 0..500 {
        puts.extend(pane.poll(ctx));
        if done(pane) {
            return puts;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the note pane never got there");
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nex-note-pane-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temp folder");
    dir
}

fn agent() -> Author {
    Author::Agent { name: "builder".into(), cli: Some("claude".into()) }
}

/// An open, loaded pane over a note "Plan" in a fresh folder.
fn open_plan(name: &str) -> (egui::Context, PathBuf, NotePane) {
    let ctx = egui::Context::default();
    let dir = temp_dir(name);
    let made = notes::create(&dir, "Plan", "first words\n", &Author::You, now_ms()).expect("the note is made");
    let mut pane = NotePane::open(&ctx, Folder::local(dir.clone()), made.file);
    wait(&ctx, &mut pane, |p| p.loaded);
    (ctx, dir, pane)
}

fn md_files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(notes::notes_dir(dir))
        .expect("the notes folder")
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|f| f.ends_with(".md"))
        .collect();
    files.sort();
    files
}

fn remote_folder() -> Folder {
    let target = crate::remote::SshTarget { opts: vec![], destination: "example-host.invalid".into() };
    Folder::remote(store::Host::ssh(target), PathBuf::from("/home/user/project"))
}

/// A closing pane's last write of `text` over `saved_text` in `file` of `dir`, with no save running.
fn close_of(dir: Folder, file: &str, saved_text: &str, text: &str) -> Close {
    Close {
        dir,
        file: file.to_string(),
        saved_text: saved_text.to_string(),
        saving_text: String::new(),
        text: text.to_string(),
        apart: false,
        tried: Vec::new(),
        copy: None,
        make_key: store::make_key(),
        note: None,
        hand: None,
    }
}
