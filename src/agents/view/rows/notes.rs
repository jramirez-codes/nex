//! A card's Notes group as rows ([`Rows::add_notes`]): the Notes row, its folders' rows
//! nested as on disk with their notes under them, the notes at the top, and `+ New note`.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use nex_host::notes::{Note, split};

use crate::agents::model::{Agent, AgentKey};
use crate::agents::view::rows::describe::host_tilde;
use crate::agents::view::rows::{Badge, Meta, NoteItem, NoteRow, Row, RowKind, Rows};
use crate::project_notes::store::Identity;
use crate::project_notes::{Folder, Library};

/// A folder of the notes folder (or its top), with what is directly in it.
#[derive(Default)]
struct Dir<'a> {
    /// By name, ignoring case and then as written.
    folders: BTreeMap<(String, &'a str), Dir<'a>>,
    /// In the library's order.
    notes: Vec<&'a Note>,
    /// Its notes at any depth.
    count: usize,
}

impl<'a> Dir<'a> {
    fn tree(list: &'a [Note]) -> Dir<'a> {
        let mut top = Dir::default();
        for n in list {
            let mut dir = &mut top;
            dir.count += 1;
            for name in split(&n.file).0.split('/').filter(|name| !name.is_empty()) {
                dir = dir.folders.entry((name.to_lowercase(), name)).or_default();
                dir.count += 1;
            }
            dir.notes.push(n);
        }
        top
    }
}

/// The key of the row `which` (a note's file) of `folder`'s group on the card of `pane`.
pub(in crate::agents::view) fn note_key(pane: AgentKey, folder: &Folder, which: &str) -> AgentKey {
    let mut h = DefaultHasher::new();
    (pane, folder, which).hash(&mut h);
    AgentKey::Note(h.finish())
}

/// What the rows of one card's group are made of.
struct Card {
    lead: Arc<Agent>,
    folder: Folder,
    team: usize,
}

impl Card {
    fn key(&self, which: &str) -> AgentKey {
        note_key(self.lead.pane, &self.folder, which)
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, parent: usize, level: usize, last: bool, name: String, meta: Vec<Meta>, item: NoteItem, key: AgentKey) -> Row {
        Row {
            agent: Arc::clone(&self.lead),
            kind: match item {
                NoteItem::Group { .. } => RowKind::NotesGroup,
                NoteItem::Folder { .. } => RowKind::NoteFolder,
                NoteItem::Note { .. } => RowKind::Note,
                NoteItem::New => RowKind::NewNote,
            },
            team: self.team,
            parent: Some(parent),
            level,
            linked: level > 0,
            last,
            badge: Badge::Idle,
            blob: None,
            name,
            task: None,
            meta,
            steps: Vec::new(),
            note: Some(NoteRow { key, folder: self.folder.clone(), item }),
        }
    }
}

fn count_words(count: usize) -> String {
    match count {
        0 => "No notes".to_string(),
        1 => "1 note".to_string(),
        _ => format!("{count} notes"),
    }
}

impl Rows {
    /// The Notes group of the card whose top row is `top`, when its agent is standalone, works
    /// in a folder and `notes` lists that folder (it doesn't for a remote folder whose host
    /// hasn't been listed, or whose nex-host is too old): the Notes row, each folder of notes
    /// with what is in it, a row per note at the top, `+ New note`. A folder without notes
    /// still gets the group.
    pub(super) fn add_notes(&mut self, team: usize, top: usize, notes: &Library) {
        let lead = Arc::clone(&self.rows[top].agent);
        let Some(folder) = self.rows[top].notes_folder() else { return };
        let Some(list) = notes.notes(&folder) else { return };
        let card = Card { lead, folder, team };
        let count = list.len();
        let shown = match card.folder.host() {
            None => crate::uri::tilde(&card.folder.dir),
            Some(_) => host_tilde(&card.folder.dir),
        };
        let group = self.rows.len();
        let meta = vec![Meta::Text(count_words(count)), Meta::Text(shown)];
        self.rows.push(card.row(top, 0, false, "Notes".into(), meta, NoteItem::Group { count }, card.key("group")));
        self.add_dir(&card, &Dir::tree(list), "", group, 1);
        self.rows.push(card.row(group, 1, true, "New note".into(), Vec::new(), NoteItem::New, card.key("+new")));
    }

    /// What is in `dir` (at `path`), under row `parent`: its folders, each followed by what
    /// is in it, then its notes. The last of them ends the connector, except at the top,
    /// where `+ New note` comes after.
    fn add_dir(&mut self, card: &Card, dir: &Dir, path: &str, parent: usize, level: usize) {
        let nested = !path.is_empty();
        for (n, ((_, name), sub)) in dir.folders.iter().enumerate() {
            let last = nested && dir.notes.is_empty() && n + 1 == dir.folders.len();
            let path = nex_host::notes::join(path, name);
            let at = self.rows.len();
            let meta = vec![Meta::Text(count_words(sub.count))];
            let key = card.key(&format!("folder:{path}"));
            let item = NoteItem::Folder { path: path.clone(), count: sub.count };
            self.rows.push(card.row(parent, level, last, name.to_string(), meta, item, key));
            self.add_dir(card, sub, &path, at, level + 1);
        }
        for (n, note) in dir.notes.iter().enumerate() {
            let who = note.started_by.as_ref().map_or("Someone", |a| a.label()).to_string();
            let mut meta = vec![Meta::Text(who)];
            if note.boxes > 0 {
                meta.push(Meta::Text(format!("{}/{} done", note.checked, note.boxes)));
            }
            let item = NoteItem::Note { file: note.file.clone(), edited_at: note.edited_at, identity: Identity::of(note) };
            let last = nested && n + 1 == dir.notes.len();
            self.rows.push(card.row(parent, level, last, note.title.clone(), meta, item, card.key(&note.file)));
        }
    }
}
