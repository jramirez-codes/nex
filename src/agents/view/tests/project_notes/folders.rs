//! Folders of notes in the group: their rows, folding, connectors and the ⋮ menu's move.

use egui::{Key, Modifiers};
use nex_host::notes::{MAX_DEPTH, split};

use super::moving::{ORDERS, moved};
use super::*;

/// Notes at `files`, the latest edited first, each titled by its file name.
pub(super) fn lib_of(files: &[&str]) -> Library {
    let mut l = Library::new();
    set(&mut l, files);
    l
}

pub(super) fn set(l: &mut Library, files: &[impl AsRef<str>]) {
    let notes = files.iter().enumerate().map(|(i, f)| {
        let title = split(f.as_ref()).1.trim_end_matches(".md");
        note(f.as_ref(), title, None, 100_000 - i as u64, 0, 0)
    });
    l.set(Folder::local(PathBuf::from(DIR)), notes.collect());
}

pub(super) const FILES: [&str; 4] = ["b.md", "Plans/x.md", "Plans/Q1/y.md", "archive/z.md"];
const ALL: [&str; 9] = ["Notes", "archive", "z", "Plans", "Q1", "y", "x", "b", "New note"];

pub(super) struct Card {
    ctx: egui::Context,
    pub(super) lib: Library,
    pub(super) agents: Agents,
    pub(super) pane: AgentsPane,
    time: f64,
    view: Viewing,
}

impl Card {
    /// An open card over `files`, settled.
    pub(super) fn new(files: &[&str]) -> Card {
        let mut pane = AgentsPane::new();
        pane.expanded.insert(key(1));
        let agents = Agents::new(vec![at(1, DIR)]);
        let mut card = Card { ctx: context(false), lib: lib_of(files), agents, pane, time: 0.0, view: on_screen(1) };
        card.settle();
        card
    }

    /// Paints one frame.
    pub(super) fn frame(&mut self) {
        let Card { ctx, pane, agents, lib, time, view } = self;
        super::super::frame_library(ctx, pane, agents, time, vec![], view, &[], lib, None);
    }

    pub(super) fn settle(&mut self) {
        settle(&self.ctx, &mut self.pane, &self.agents, &self.lib, &mut self.time, &self.view);
    }

    fn click(&mut self, at: Pos2) {
        click_at(&self.ctx, &mut self.pane, &self.agents, &self.lib, &mut self.time, at, &self.view);
        self.settle();
    }

    /// The names of the rows shown, under the card's top row.
    pub(super) fn names(&self) -> Vec<String> {
        let l = laid(&self.pane);
        l.layout.rows[1..].iter().map(|p| l.rows.rows[p.row].name.clone()).collect()
    }

    pub(super) fn row(&self, name: &str) -> AgentKey {
        let l = laid(&self.pane);
        l.rows.rows.iter().find(|r| r.name == name).map(Row::key).expect("a row")
    }

    /// Where the chevron or ⋮ of the row named `name` is.
    fn icon(&self, name: &str) -> Pos2 {
        let (l, key) = (laid(&self.pane), self.row(name));
        let at = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key).expect("shown");
        let r = self.pane.targets.iter().find(|(t, _)| *t == Target::Row(key)).expect("a stop").1;
        let r = r.translate(Vec2::new(0.0, self.pane.view.inset - self.pane.scroll.pos));
        Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
    }

    pub(super) fn click_row(&mut self, name: &str) {
        let at = on(&self.pane, self.row(name));
        self.click(at);
    }

    fn click_icon(&mut self, name: &str) {
        let at = self.icon(name);
        self.click(at);
    }

    pub(super) fn press(&mut self, key: Key) {
        assert!(self.pane.key(key, Modifiers::NONE));
        self.settle();
    }
}

#[test]
fn folders_come_first_by_name_each_with_its_notes_nested_under_it() {
    let rows = rows_with(vec![at(1, DIR)], &lib_of(&FILES));
    let got: Vec<_> = rows.rows[1..].iter().map(|r| (r.name.as_str(), r.level, r.parent.expect("a parent"), r.last)).collect();
    let want = [
        ("Notes", 0, 0, false),
        ("archive", 1, 1, false),
        ("z", 2, 2, true),
        ("Plans", 1, 1, false),
        ("Q1", 2, 4, false),
        ("y", 3, 5, true),
        ("x", 2, 4, true),
        ("b", 1, 1, false),
        ("New note", 1, 1, true),
    ];
    assert_eq!(got, want);
    let folders: Vec<_> = rows.rows.iter().filter(|r| r.kind == RowKind::NoteFolder).collect();
    let metas: Vec<_> = folders.iter().map(|r| r.meta.clone()).collect();
    let words = |w: &str| vec![Meta::Text(w.into())];
    assert_eq!(metas, [words("1 note"), words("2 notes"), words("1 note")]);
    let q1 = &folders[2].note.as_ref().expect("a note row").item;
    assert_eq!(*q1, NoteItem::Folder { path: "Plans/Q1".into(), count: 1 });
    assert!(folders.iter().all(|r| r.linked && r.kind.is_note()));
    assert_eq!(rows.rows[1].meta[0], Meta::Text("4 notes".into()));
}

#[test]
fn two_agents_in_a_directory_have_folder_rows_of_their_own() {
    let rows = rows_with(vec![at(1, DIR), at(2, DIR)], &lib_of(&FILES));
    let keys: Vec<_> = rows.rows.iter().filter(|r| r.kind == RowKind::NoteFolder).map(Row::key).collect();
    assert_eq!(keys.len(), 6);
    assert_eq!(keys.iter().collect::<HashSet<_>>().len(), 6);
}

#[test]
fn a_click_on_a_folder_folds_all_that_is_under_it() {
    let folded = ["Notes", "archive", "z", "Plans", "b", "New note"];
    let without_y = ["Notes", "archive", "z", "Plans", "Q1", "x", "b", "New note"];
    for by_chevron in [false, true] {
        let mut card = Card::new(&FILES);
        let toggle = |card: &mut Card, name| if by_chevron { card.click_icon(name) } else { card.click_row(name) };
        assert_eq!(card.names(), ALL);
        toggle(&mut card, "Plans");
        assert_eq!(card.names(), folded, "{by_chevron}");
        toggle(&mut card, "Plans");
        assert_eq!(card.names(), ALL, "{by_chevron}");
        toggle(&mut card, "Q1");
        assert_eq!(card.names(), without_y);
        toggle(&mut card, "Plans");
        toggle(&mut card, "Plans");
        assert_eq!(card.names(), without_y, "a nested folder stays closed");
        assert!(card.pane.requests.is_empty());
    }
}

#[test]
fn enter_and_space_fold_a_folder() {
    for key in [Key::Enter, Key::Space] {
        let mut card = Card::new(&FILES);
        card.pane.selected = Some(card.row("Plans"));
        card.press(key);
        assert_eq!(card.names(), ["Notes", "archive", "z", "Plans", "b", "New note"], "{key:?}");
        card.press(key);
        assert_eq!(card.names(), ALL, "{key:?}");
        assert!(card.pane.requests.is_empty());
    }
}

#[test]
fn closing_a_folder_over_the_selected_note_selects_the_folder() {
    let mut card = Card::new(&FILES);
    card.pane.selected = Some(card.row("y"));
    card.click_icon("Plans");
    assert_eq!(card.pane.selected, Some(card.row("Plans")));
}

#[test]
fn on_the_phone_folder_rows_are_tall_enough_and_hold_their_text_at_any_depth() {
    let deep = format!("{}n.md", "folder/".repeat(MAX_DEPTH));
    let rows = rows_with(vec![at(1, DIR)], &lib_of(&[&deep]));
    let l = layout(&rows, 400.0, &open_all(&rows));
    assert!(l.metrics.narrow);
    let folders: Vec<_> = l.rows.iter().filter(|p| rows.rows[p.row].kind == RowKind::NoteFolder).collect();
    assert_eq!(folders.len(), MAX_DEPTH);
    for p in folders {
        assert!(p.rect.height() >= 44.0, "{}", p.rect.height());
        // Room for a name between the tile and the chevron.
        assert!(p.rect.right() - l.metrics.pad - 24.0 - p.text_x > 100.0, "{p:?}", p = p.text_x);
        assert!(p.rect.contains_rect(p.avatar));
    }
}

#[test]
fn a_closed_folder_has_no_connectors_and_an_open_ones_last_child_ends_its_line() {
    let rows = rows_with(vec![at(1, DIR)], &lib_of(&FILES));
    let find = |name: &str| rows.rows.iter().position(|r| r.name == name).expect("a row");
    let mut open = open_all(&rows);
    for closed in [false, true] {
        if closed {
            open.remove(&rows.rows[find("Plans")].key());
        }
        let l = layout(&rows, 800.0, &open);
        let placed = |name: &str| l.rows.iter().find(|p| p.row == find(name));
        let plans = placed("Plans").expect("shown");
        let column = plans.avatar.center().x;
        let hanging: Vec<_> = l.slots.iter().filter(|(r, _)| (r.left() - column).abs() < 0.01 && r.top() >= plans.avatar.bottom()).collect();
        if closed {
            assert!(hanging.is_empty(), "{hanging:?}");
            assert!(placed("x").is_none());
            continue;
        }
        let x = placed("x").expect("shown");
        let arm = l.slots.iter().find(|(r, _)| r.width() > 0.0 && x.rect.contains(Pos2::new(x.rect.center().x, r.center().y)));
        let (arm, ends) = arm.expect("an arm");
        assert!(*ends && (arm.left() - column).abs() < 0.01);
    }
}

#[test]
fn the_menu_moves_or_deletes_a_note_and_folders_have_none() {
    let identity = || identity(99_998, None);
    let folder = || Folder::local(PathBuf::from(DIR));
    let (file, title) = ("Plans/Q1/y.md".to_string(), "y".to_string());
    let moves = Request::MoveNote { folder: folder(), file: file.clone(), title: title.clone(), identity: identity() };
    let deletes = Request::DeleteNote { folder: folder(), file, title, identity: identity() };
    for (down, want) in [(35.0, moves), (70.0, deletes)] {
        let mut card = Card::new(&FILES);
        let more = card.icon("y");
        card.click(more);
        card.click(more + Vec2::new(-50.0, down));
        assert_eq!(card.pane.requests, [want]);
    }
    let mut card = Card::new(&FILES);
    for name in ["Plans", "Notes"] {
        let spot = on(&card.pane, card.row(name));
        let Card { ctx, pane, agents, lib, time, view } = &mut card;
        for pressed in [true, false] {
            let button = egui::Event::PointerButton { pos: spot, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
            super::super::frame_library(ctx, pane, agents, time, vec![egui::Event::PointerMoved(spot), button], view, &[], lib, None);
        }
        card.settle();
        assert!(!egui::Popup::is_any_open(&card.ctx), "{name}");
    }
}

/// A small xorshift generator.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    /// A note's path, up to four folders deep, its name `id`.
    fn path(&mut self, id: usize) -> String {
        let mut path = String::new();
        for _ in 0..self.below(5) {
            path.push_str(["a", "b", "B", "Plans"][self.below(4)]);
            path.push('/');
        }
        format!("{path}n{id}.md")
    }
}

#[test]
fn random_folding_and_moving_places_a_row_exactly_when_what_holds_it_is_open() {
    for seed in 0..30u64 {
        let mut random = Random((seed + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let mut files: Vec<String> = (0..random.below(6)).map(|id| random.path(id)).collect();
        let mut next = files.len();
        let mut card = Card::new(&[]);
        let (mut group_open, mut closed) = (true, HashSet::<String>::new());
        for step in 0..40 {
            let at_step = format!("seed {seed} step {step}");
            match random.below(5) {
                0 => {
                    files.insert(0, random.path(next));
                    next += 1;
                }
                // Move a note, half the time the selected one, which the selection follows.
                1 if !files.is_empty() => {
                    let selected = selected_file(&card);
                    let chosen = selected.as_ref().filter(|_| random.below(2) == 0).and_then(|f| files.iter().position(|x| x == f));
                    let n = chosen.unwrap_or_else(|| random.below(files.len()));
                    let followed = selected.as_deref() == Some(files[n].as_str());
                    let to = random.path(0);
                    let new = nex_host::notes::join(split(&to).0, split(&files[n]).1);
                    if new != files[n] {
                        let order = ORDERS[random.below(3)];
                        moved(&mut card, &mut files, n, &new, order);
                        if followed {
                            assert_eq!(card.pane.selected, Some(holder(&card, &new, &closed)), "{at_step}: {order:?} {new}");
                        }
                    }
                }
                2 => {
                    let l = laid(&card.pane);
                    let shown = l.layout.rows.iter().map(|p| &l.rows.rows[p.row]);
                    let notes: Vec<AgentKey> = shown.filter(|r| r.kind == RowKind::Note).map(Row::key).collect();
                    if !notes.is_empty() {
                        card.pane.selected = Some(notes[random.below(notes.len())]);
                    }
                }
                _ => {
                    let l = laid(&card.pane);
                    let folds = |r: &&Row| matches!(r.kind, RowKind::NotesGroup | RowKind::NoteFolder);
                    let rows: Vec<&Row> = l.layout.rows.iter().map(|p| &l.rows.rows[p.row]).filter(folds).collect();
                    let row = rows[random.below(rows.len())];
                    match &row.note.as_ref().expect("a note row").item {
                        NoteItem::Folder { path, .. } => {
                            if !closed.remove(path) {
                                closed.insert(path.clone());
                            }
                        }
                        _ => group_open = !group_open,
                    }
                    assert!(card.pane.note_click(row.key()), "{at_step}");
                }
            }
            set(&mut card.lib, &files);
            for _ in 0..2 {
                card.frame();
            }
            check(&card, &files, group_open, &closed, &at_step);
        }
    }
}

/// The file of the note whose row is selected.
fn selected_file(card: &Card) -> Option<String> {
    let rows = &laid(&card.pane).rows;
    let row = rows.rows.iter().find(|r| Some(r.key()) == card.pane.selected)?;
    match &row.note.as_ref()?.item {
        NoteItem::Note { file, .. } => Some(file.clone()),
        _ => None,
    }
}

/// The row the selection belongs on for the note `file`: its own, or the outermost of the
/// `closed` folders it is in.
fn holder(card: &Card, file: &str, closed: &HashSet<String>) -> AgentKey {
    let folder = split(file).0;
    let ends = folder.match_indices('/').map(|(i, _)| i).chain((!folder.is_empty()).then_some(folder.len()));
    let shut = ends.map(|end| &folder[..end]).find(|path| closed.contains(*path));
    let rows = &laid(&card.pane).rows;
    let found = rows.rows.iter().find(|r| match r.note.as_ref().map(|n| &n.item) {
        Some(NoteItem::Folder { path, .. }) => shut == Some(path.as_str()),
        Some(NoteItem::Note { file: of, .. }) => shut.is_none() && of == file,
        _ => false,
    });
    found.map(Row::key).expect("its row")
}

/// What must hold of the rows of `card` over `files`, and of their layout.
fn check(card: &Card, files: &[String], group_open: bool, closed: &HashSet<String>, at_step: &str) {
    let rows = &laid(&card.pane).rows;
    let (mut notes, mut folders, mut keys) = (Vec::new(), HashSet::new(), HashSet::new());
    for (i, row) in rows.rows.iter().enumerate() {
        assert!(keys.insert(row.key()), "{at_step}: a key twice");
        let Some(note) = &row.note else { continue };
        let parent = &rows.rows[row.parent.expect("a parent")];
        let holder = match parent.note.as_ref().map(|n| &n.item) {
            Some(NoteItem::Folder { path, .. }) => path.as_str(),
            _ => "",
        };
        if !matches!(note.item, NoteItem::Group { .. }) {
            assert!(row.parent < Some(i), "{at_step}: after what holds it");
            assert_eq!(row.level, parent.level + 1, "{at_step}");
        }
        match &note.item {
            NoteItem::Note { file, .. } => {
                assert_eq!(split(file).0, holder, "{at_step}: {file}");
                notes.push(file.clone());
            }
            NoteItem::Folder { path, count } => {
                assert_eq!(split(path).0, holder, "{at_step}: {path}");
                assert!(folders.insert(path.clone()), "{at_step}: {path} twice");
                let under = format!("{path}/");
                assert_eq!(*count, files.iter().filter(|f| f.starts_with(&under)).count(), "{at_step}: {path}");
            }
            NoteItem::Group { .. } | NoteItem::New => {}
        }
    }
    let mut want = files.to_vec();
    want.sort();
    notes.sort();
    assert_eq!(notes, want, "{at_step}: each note once");

    for width in [800.0, 400.0] {
        let l = layout(rows, width, &card.pane.view.open);
        let placed: HashSet<usize> = l.rows.iter().map(|p| p.row).collect();
        for (i, row) in rows.rows.iter().enumerate() {
            let mut shown = true;
            let mut up = row.parent;
            while let Some(p) = up {
                shown &= match rows.rows[p].note.as_ref().map(|n| &n.item) {
                    Some(NoteItem::Group { .. }) => group_open,
                    Some(NoteItem::Folder { path, .. }) => !closed.contains(path),
                    _ => true,
                };
                up = rows.rows[p].parent;
            }
            assert_eq!(placed.contains(&i), shown, "{at_step} at {width}: {}", row.name);
        }
        let card_rect = l.cards[0].1;
        for p in &l.rows {
            assert!(card_rect.expand(0.01).contains_rect(p.rect), "{at_step} at {width}");
        }
        for pair in l.rows.windows(2) {
            assert!(pair[1].rect.top() >= pair[0].rect.bottom() - 0.01, "{at_step} at {width}");
        }
    }
}
