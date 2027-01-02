//! The Notes group in an agent's card, local or remote. The helpers several files share are
//! here:
//!
//! - `rows`: which cards get a group, and what its rows say.
//! - `layout`: where the rows go.
//! - `folding`: open, folded, clicks, glass and sliding.
//! - `menu`: the ⋮ menu, right click, long touch and delete.
//! - `folders`: folders of notes, and moving a note to one.
//! - `highlight`: clicks on notes rows leave the glass on the viewed agent.
//! - `moving`: the selection follows a moved note.
//! - `depth`: the indent of nested folders.

use std::collections::HashSet;
use std::path::PathBuf;

use super::frame::{context, laid};
use super::*;
use crate::agents::Request;
use crate::agents::Target;
use crate::agents::view::Frame;
use crate::agents::view::layout::{Layout, Metrics, Placed, layout};
use crate::agents::view::paint::{self, RowLook};
use crate::agents::view::rows::{Meta, NoteItem, Row, RowKind, Rows};
use crate::project_notes::store::{Host, Identity};
use crate::project_notes::{Author, Folder, Note};
use crate::ui::theme::Theme;
use crate::ui::widgets::PaneFrame;
use std::time::Instant;

mod depth;
mod folders;
mod folding;
mod highlight;
mod layout;
mod menu;
mod moving;
mod rows;
mod same_tab;

pub(super) const DIR: &str = "/tmp/demo";

fn identity(started_at: u64, started_by: Option<Author>) -> Identity {
    Identity { started_at, started_by }
}

fn note(file: &str, title: &str, by: Option<Author>, edited_at: u64, checked: usize, boxes: usize) -> Note {
    Note {
        file: file.into(),
        title: title.into(),
        started_by: by.clone(),
        started_at: edited_at,
        edited_by: by,
        edited_at,
        checked,
        boxes,
        fresh: Vec::new(),
    }
}

/// A library with three notes in `/tmp/demo`: the latest edited first.
pub(super) fn library() -> Library {
    let mut l = Library::new();
    l.set(
        Folder::local(PathBuf::from(DIR)),
        vec![
            note("checklist.md", "Release checklist", Some(Author::You), 3000, 4, 9),
            note("ideas.md", "Wave ideas", Some(Author::Agent { name: "builder".into(), cli: None }), 2000, 0, 0),
            note("loose.md", "Loose", None, 1000, 0, 0),
        ],
    );
    l
}

/// Agent `pane` working in `dir`.
fn at(pane: u64, dir: &str) -> Agent {
    Agent { cwd: Some(PathBuf::from(dir)), ..agent(pane, None) }
}

fn rows_with(agents: Vec<Agent>, lib: &Library) -> Rows {
    Rows::new(&Agents::new(agents), lib)
}

fn kinds(rows: &Rows) -> Vec<RowKind> {
    rows.rows.iter().map(|r| r.kind).collect()
}

fn group_of(rows: &Rows, team: usize) -> &Row {
    &rows.rows[rows.teams[team].notes]
}

fn open_all(rows: &Rows) -> HashSet<AgentKey> {
    rows.rows.iter().map(Row::key).collect()
}

fn remote_target() -> crate::remote::SshTarget {
    crate::remote::SshTarget { opts: vec![], destination: "example-host".into() }
}

/// Agent `pane` on `example-host`, working in `dir`.
fn remote_at(pane: u64, dir: &str) -> Agent {
    Agent {
        source: Source::Remote { host: "example-host".into(), target: remote_target(), session: "s1".into(), pane: None, asleep: false },
        ..at(pane, dir)
    }
}

fn remote_folder(dir: &str) -> Folder {
    Folder::remote(Host::ssh(remote_target()), PathBuf::from(dir))
}

/// Settles frames of `pane` over `agents` and `lib` looking at `viewing`.
fn settle(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, viewing: &Viewing) {
    for _ in 0..24 {
        super::frame_library(ctx, pane, agents, time, vec![], viewing, &[], lib, None);
    }
}

/// A click at `at`, with the library.
fn click_at(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, at: Pos2, viewing: &Viewing) {
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
        super::frame_library(ctx, pane, agents, time, events, viewing, &[], lib, None);
    }
}

/// A point on the row of `key` clear of its chevron.
fn on(pane: &AgentsPane, key: AgentKey) -> Pos2 {
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key)).expect("a stop").1;
    r.translate(Vec2::new(0.0, pane.view.inset - pane.scroll.pos)).left_top() + Vec2::new(150.0, 15.0)
}

fn on_screen(pane: u64) -> Viewing {
    Viewing { panes: vec![pane], primary: Some(pane), pinned: vec![] }
}

fn row_key(pane: &AgentsPane, kind: RowKind, n: usize) -> AgentKey {
    let l = laid(pane);
    l.rows.rows.iter().filter(|r| r.kind == kind).nth(n).map(Row::key).expect("a row")
}

fn shown(pane: &AgentsPane) -> usize {
    laid(pane).layout.rows.len()
}
