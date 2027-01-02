//! The tests that need a notes folder, and what they share.
//!
//! ```text
//! making.rs    making notes, keyed makes, the folder's ignore file
//! saving.rs    saving and renaming
//! deleting.rs  deleting, and following a renamed note
//! fresh.rs     the lines agents changed that you haven't read
//! moves.rs     what an agent moved, marked where it landed
//! outside.rs   changes made to a file by anything but nex
//! listing.rs   listing, reading and finding
//! folders.rs   notes in folders, and moving them
//! guards.rs    what is and isn't read: names, links, the limit
//! moving.rs    clashes, tidying and undoing a move
//! ```
//!
//! Start with `making.rs`.

mod deleting;
mod folders;
mod fresh;
mod guards;
mod listing;
mod making;
mod moves;
mod moving;
mod outside;
mod saving;

use std::io::{self, Write};
use std::path::Path;
use std::time::{Duration, UNIX_EPOCH};

use super::index::load_index;
#[cfg(unix)]
use super::index::{lock, store_index};
#[cfg(unix)]
use super::listing::SLACK_MS;
use super::*;
use crate::testing::tmp;
use crate::util::now_ms;

fn agent() -> Author {
    Author::Agent { name: "builder".into(), cli: Some("claude".into()) }
}

/// Write `text` to a note's file as something else than nex does, a second ago: a read doesn't
/// wait for more of it.
fn write_earlier(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    let earlier = std::time::SystemTime::now() - Duration::from_secs(1);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(earlier).unwrap();
}

fn leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(notes_dir(dir)).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".tmp")).collect()
}

fn md_count(dir: &Path) -> usize {
    std::fs::read_dir(notes_dir(dir)).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().ends_with(".md")).count()
}
