//! The Notes group in an agent's card, local or remote: which cards get one, what its rows say, where
//! they go, how it folds, what clicks on it ask for, and when its rows are made again.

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

const DIR: &str = "/tmp/demo";

fn identity(started_at: u64, started_by: Option<Author>) -> Identity {
    Identity { started_at, started_by }
}

fn note(file: &str, title: &str, by: Option<Author>, edited_at: u64, checked: usize, boxes: usize) -> Note {
    Note { file: file.into(), title: title.into(), started_by: by.clone(), started_at: edited_at, edited_by: by, edited_at, checked, boxes }
}

/// A library with three notes in `/tmp/demo`: the latest edited first.
fn library() -> Library {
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

#[test]
fn a_local_agent_whose_folder_has_notes_gets_a_group_after_its_members() {
    let rows = rows_with(vec![at(1, DIR), helper(2, "build", None, 2)], &library());
    use RowKind::*;
    assert_eq!(kinds(&rows), [Agent, Sub, NotesGroup, Note, Note, Note, NewNote]);
    let team = &rows.teams[0];
    assert_eq!((team.rows.clone(), team.notes), (0..7, 2));
    assert_eq!(team.members(), 1..2);
    assert!(team.is_team(), "it has a member");
    let names: Vec<&str> = rows.rows[2..].iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Notes", "Release checklist", "Wave ideas", "Loose", "New note"]);
    assert!(rows.rows[2..].iter().all(|r| r.note.is_some() && r.team == 0));
    assert_eq!(rows.rows[2].parent, Some(0));
    assert!(rows.rows[3..].iter().all(|r| r.parent == Some(2)));
}

#[test]
fn a_folder_without_notes_gets_a_group_with_just_new_note() {
    let rows = rows_with(vec![at(1, DIR)], &Library::new());
    use RowKind::*;
    assert_eq!(kinds(&rows), [Agent, NotesGroup, NewNote]);
    let text = |s: &str| Meta::Text(s.into());
    assert_eq!(rows.rows[1].meta, [text("No notes"), text(DIR)]);
    assert!(matches!(rows.rows[1].note.as_ref().map(|n| &n.item), Some(NoteItem::Group { count: 0 })));
    assert!(rows.rows[2].last && rows.rows[2].parent == Some(1), "+ New note hangs on the └ elbow");
    assert_eq!(rows.teams[0].notes, 1);

    // Closed card: only the top row; open but folded: the Notes row; open: `+ New note` too.
    assert_eq!(layout(&rows, 800.0, &HashSet::new()).rows.len(), 1);
    assert_eq!(layout(&rows, 800.0, &HashSet::from([key(1)])).rows.len(), 2);
    assert_eq!(layout(&rows, 800.0, &open_all(&rows)).rows.len(), 3);
}

#[test]
fn pipelines_stages_and_agents_without_a_folder_get_none() {
    let lib = library();
    let pipe = Agent { cwd: Some(PathBuf::from(DIR)), ..pipeline(1, Status::Working) };
    let stage = Agent { cwd: Some(PathBuf::from(DIR)), ..agent(2, Some(1)) };
    let nowhere = agent(3, None);
    assert!(nowhere.cwd.is_none());
    let rows = rows_with(vec![pipe, stage, nowhere], &lib);
    assert!(rows.rows.iter().all(|r| r.note.is_none()), "a pipeline, its stage, and an agent with no folder");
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

#[test]
fn a_remote_agent_gets_its_hosts_notes() {
    let mut lib = Library::new();
    lib.set(remote_folder(DIR), vec![note("a.md", "Remote A", None, 2, 0, 0), note("b.md", "Remote B", None, 1, 0, 0)]);
    let rows = rows_with(vec![remote_at(1, DIR)], &lib);
    use RowKind::*;
    assert_eq!(kinds(&rows), [Agent, NotesGroup, Note, Note, NewNote]);
    let names: Vec<&str> = rows.rows[1..].iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Notes", "Remote A", "Remote B", "New note"]);
    assert_eq!(rows.rows[1].meta[0], Meta::Text("2 notes".into()));
    assert_eq!(rows.rows[0].notes_folder(), Some(remote_folder(DIR)));
    assert_eq!(group_of(&rows, 0).note.as_ref().map(|n| n.folder.clone()), Some(remote_folder(DIR)));

    // The same path listed only on this machine says nothing about the host's.
    let mut local_only = Library::new();
    local_only.set(Folder::local(PathBuf::from(DIR)), vec![note("a.md", "Local A", None, 1, 0, 0)]);
    let rows = rows_with(vec![remote_at(1, DIR)], &local_only);
    assert_eq!(kinds(&rows), [Agent]);
}

#[test]
fn an_unlisted_or_old_host_shows_no_group() {
    let rows = rows_with(vec![remote_at(1, DIR)], &Library::new());
    assert_eq!(kinds(&rows), [RowKind::Agent]);
    assert!(rows.rows.iter().all(|r| r.note.is_none()), "no `No notes`, no `+ New note`");
}

#[test]
fn new_note_on_an_empty_group_asks_for_a_note_in_that_folder() {
    let view = on_screen(1);
    let mut remote_lib = Library::new();
    remote_lib.set(remote_folder(DIR), vec![]);
    for (agent, lib, folder) in [(at(1, DIR), Library::new(), Folder::local(PathBuf::from(DIR))), (remote_at(1, DIR), remote_lib, remote_folder(DIR))]
    {
        let ctx = context(false);
        let agents = Agents::new(vec![agent]);
        let (mut pane, mut time) = (AgentsPane::new(), 0.0);
        pane.expanded.insert(key(1));
        settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
        if shown(&pane) == 2 {
            // Not on screen (a remote card isn't): folded, so open it first.
            let group = row_key(&pane, RowKind::NotesGroup, 0);
            let at = on(&pane, group);
            click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
            settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
            assert!(pane.requests.is_empty(), "folding asks the app for nothing");
        }
        assert_eq!(shown(&pane), 3, "the group is open");
        let new = row_key(&pane, RowKind::NewNote, 0);
        let at = on(&pane, new);
        click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
        assert_eq!(pane.requests, vec![Request::NewNote { folder }]);
    }
}

#[test]
fn two_agents_in_one_folder_each_have_a_group_with_keys_of_their_own() {
    let rows = rows_with(vec![at(1, DIR), at(2, DIR)], &library());
    assert_eq!(rows.rows.len(), 12);
    let keys: HashSet<AgentKey> = rows.rows.iter().map(Row::key).collect();
    assert_eq!(keys.len(), 12, "every row has its own key");
    assert!(rows.rows.iter().filter(|r| r.note.is_some()).all(|r| matches!(r.key(), AgentKey::Note(_))));
    assert_eq!(rows.index.len(), 12);
}

#[test]
fn the_rows_say_what_the_notes_are() {
    let rows = rows_with(vec![at(1, DIR)], &library());
    let words = |r: &Row| r.meta.iter().map(|m| format!("{m:?}")).collect::<Vec<_>>();
    let text = |s: &str| format!("{:?}", Meta::Text(s.into()));
    assert_eq!(words(&rows.rows[1]), [text("3 notes"), text(DIR)]);
    assert_eq!(words(&rows.rows[2]), [text("You"), text("4/9 done")]);
    assert_eq!(words(&rows.rows[3]), [text("builder")], "no count without checkboxes");
    assert_eq!(words(&rows.rows[4]), [text("Someone")], "nothing recorded who started it");
    assert!(rows.rows[5].meta.is_empty());
    let NoteItem::Note { file, edited_at, .. } = &rows.rows[2].note.as_ref().expect("a note").item else { panic!("a note") };
    assert_eq!((file.as_str(), *edited_at), ("checklist.md", 3000));

    let mut one = Library::new();
    one.set(Folder::local(PathBuf::from(DIR)), vec![note("a.md", "A", None, 1, 0, 0)]);
    let rows = rows_with(vec![at(1, DIR)], &one);
    assert_eq!(rows.rows[1].meta[0], Meta::Text("1 note".into()));
}

#[test]
fn a_lone_agent_with_notes_isnt_a_team() {
    let rows = rows_with(vec![at(1, DIR)], &library());
    assert!(!rows.teams[0].is_team());
    assert_eq!(rows.teams[0].notes, 1);
    assert!(!rows.breathes);
    let mut working = at(1, DIR);
    working.status = Status::Idle;
    assert!(rows_with(vec![working], &library()).counts.is_empty(), "the counts don't see notes rows");
}

#[test]
fn an_open_card_has_its_notes_row_at_its_level_then_linked_notes_and_a_last_new_note() {
    let rows = rows_with(vec![at(1, DIR)], &library());
    let open = open_all(&rows);
    let l = layout(&rows, 800.0, &open);
    assert_eq!(l.rows.len(), 6);
    let placed = |i: usize| &l.rows[i];
    let m = l.metrics;
    assert_eq!((rows.rows[1].level, rows.rows[1].linked), (0, false));
    assert!(rows.rows[2..].iter().all(|r| r.level == 1 && r.linked));
    assert!(rows.rows[5].last && !rows.rows[4].last);
    // The Notes row's tile sits at the card's level, as a nested run's; a note's one step in.
    assert_eq!(placed(1).avatar.left() - placed(0).rect.left(), m.pad);
    assert_eq!(placed(2).avatar.left() - placed(0).rect.left(), m.pad + m.step);
    assert_eq!(placed(1).avatar.size(), Vec2::splat(m.sub_avatar));
    // Heights: every notes row is two lines, as a member's.
    let two = 2.0 * m.sub_pad + 2.0 * m.pitch;
    // (`+ New note`, the card's last, ends at the card's bottom padding.)
    for i in 1..5 {
        assert_eq!(placed(i).rect.height(), two);
    }
    // Connectors: as under a nested run, the Notes row has none, and each note and
    // `+ New note` has an elbow off the Notes row's tile, the last ending there.
    let arms: Vec<(Rect, bool)> = l.slots.iter().copied().filter(|(r, _)| r.width() > 0.0).collect();
    assert_eq!(arms.len(), 4);
    assert_eq!(arms.iter().filter(|a| a.1).count(), 1, "└ for + New note, ├ for each note");
    let at_row = |i: usize, r: &Rect| r.center().y >= placed(i).rect.top() && r.center().y < placed(i).rect.bottom();
    assert!(arms.iter().all(|(r, _)| !at_row(0, r) && !at_row(1, r)));
    // The notes' line comes down from under the Notes row's icon.
    let icon_x = placed(1).avatar.center().x;
    assert!(l.slots.iter().all(|(r, _)| r.left() >= icon_x - 0.01));
    assert!(l.slots.iter().any(|(r, _)| r.width() == 0.0 && (r.left() - icon_x).abs() < 0.01 && r.top() >= placed(1).avatar.bottom()));
}

#[test]
fn a_folded_group_places_the_top_row_and_the_notes_row_and_no_connectors() {
    let rows = rows_with(vec![at(1, DIR)], &library());
    let open = HashSet::from([key(1)]);
    let l = layout(&rows, 800.0, &open);
    assert_eq!(l.rows.len(), 2);
    assert_eq!(rows.rows[l.rows[1].row].kind, RowKind::NotesGroup);
    // The Notes row sits at its agent's level with no connector, as a nested run does.
    assert!(l.slots.is_empty(), "{:?}", l.slots);
}

#[test]
fn an_open_card_ending_with_new_note_has_its_top_padding_below_it() {
    // A short top row (no task) and a full one (a task on line 2).
    let full = Agent { task: Some("Write the parser".into()), ..at(1, DIR) };
    for agent in [at(1, DIR), full] {
        let rows = rows_with(vec![agent], &library());
        for width in [800.0, 400.0] {
            for (open, last) in [(open_all(&rows), 5), (HashSet::from([key(1)]), 1)] {
                let l = layout(&rows, width, &open);
                let card = l.cards[0].1;
                assert_eq!(l.rows.len(), last + 1);
                let below = card.bottom() - l.rows[last].avatar.bottom();
                let above = l.rows[0].avatar.top() - card.top();
                assert!((below - above).abs() < 0.5, "{width}: {below} below, {above} above");
                // Nothing past the card's edge: every row ends inside it.
                assert!(l.rows.iter().all(|p| p.rect.bottom() <= card.bottom() + 0.01), "{width}");
            }
        }
    }
}

#[test]
fn the_notes_sections_tiles_are_evenly_spaced() {
    let rows = rows_with(vec![at(1, DIR), helper(2, "build", None, 2)], &library());
    for width in [800.0, 400.0] {
        let l = layout(&rows, width, &open_all(&rows));
        let notes: Vec<_> = l.rows.iter().filter(|p| rows.rows[p.row].kind.is_note()).collect();
        assert_eq!(notes.len(), 5);
        let step = notes[1].avatar.center().y - notes[0].avatar.center().y;
        for w in notes.windows(2) {
            assert!((w[1].avatar.center().y - w[0].avatar.center().y - step).abs() < 0.01, "{width}");
        }
        let member = l.rows.iter().find(|p| rows.rows[p.row].kind == RowKind::Sub && rows.rows[p.row].task.is_none()).expect("a member");
        // The card's last row ends at the card's bottom padding; the others are a member's height.
        for p in &notes[..notes.len() - 1] {
            assert_eq!(p.rect.height(), member.rect.height(), "{width}");
        }
    }
}

#[test]
fn a_closed_team_hides_its_members_and_notes() {
    let rows = rows_with(vec![at(1, DIR), helper(2, "build", None, 2)], &library());
    assert!(rows.teams[0].opens() && rows.teams[0].is_team());
    let mut open = open_all(&rows);
    open.remove(&key(1));
    let l: Layout = layout(&rows, 800.0, &open);
    let shown: Vec<RowKind> = l.rows.iter().map(|p| rows.rows[p.row].kind).collect();
    assert_eq!(shown, [RowKind::Agent], "no member, Notes row, note or + New note");
    assert!(l.slots.is_empty());
    // Open: the member, the Notes row, its notes.
    let l = layout(&rows, 800.0, &open_all(&rows));
    assert_eq!(l.rows.len(), 1 + 1 + 1 + 3 + 1);
}

#[test]
fn a_lone_agent_collapsed_shows_one_row_and_expanded_shows_its_notes_group() {
    let rows = rows_with(vec![at(1, DIR)], &library());
    assert!(rows.teams[0].opens());
    assert!(!rows.teams[0].is_team());
    assert_eq!(layout(&rows, 800.0, &HashSet::new()).rows.len(), 1);
    let l = layout(&rows, 800.0, &open_all(&rows));
    let shown: Vec<RowKind> = l.rows.iter().map(|p| rows.rows[p.row].kind).collect();
    use RowKind::*;
    assert_eq!(shown, [Agent, NotesGroup, Note, Note, Note, NewNote]);
    // Open, the group folded: the top row and the Notes row.
    assert_eq!(layout(&rows, 800.0, &HashSet::from([key(1)])).rows.len(), 2);
}

#[test]
fn a_pipeline_has_no_notes_and_no_chevron_of_its_own_beyond_its_stages() {
    let lone = Agent { cwd: Some(PathBuf::from(DIR)), ..pipeline(1, Status::Idle) };
    let rows = rows_with(vec![lone.clone()], &library());
    assert!(!rows.teams[0].opens());
    assert!(rows.rows.iter().all(|r| !r.kind.is_note()));
    let mut stage = at(2, DIR);
    stage.team.parent = Some(key(1));
    let rows = rows_with(vec![lone, stage], &library());
    let team = &rows.teams[0];
    assert_eq!(team.opens(), team.is_team());
    assert!(team.opens());
    assert!(rows.rows.iter().all(|r| !r.kind.is_note()));
}

/// An agent with a run nested under it (a stage under that) and a Notes group.
fn nested_run_and_notes() -> Rows {
    let mut run = pipeline(2, Status::Working);
    run.team = Team { parent: Some(key(1)), started: 10, ..run.team };
    let mut stage = agent(5, None);
    stage.team.parent = Some(key(2));
    rows_with(vec![at(1, DIR), run, stage], &library())
}

#[test]
fn notes_rows_sit_as_a_nested_pipeline_does() {
    let rows = nested_run_and_notes();
    let team = &rows.teams[0];
    assert!(rows.rows[team.notes].kind == RowKind::NotesGroup, "the card has a Notes group");
    for width in [800.0, 400.0] {
        let l = layout(&rows, width, &open_all(&rows));
        let m = l.metrics;
        let placed = |kind: fn(&Row) -> bool| l.rows.iter().filter(|p| kind(&rows.rows[p.row])).collect::<Vec<_>>();
        let run = placed(|r| r.key() == key(2))[0];
        let group = placed(|r| r.kind == RowKind::NotesGroup)[0];
        let stage = placed(|r| r.key() == key(5))[0];
        // The Notes row sits where the nested run does: its tile and text start at the run's.
        assert_eq!(
            (group.level, group.avatar.left(), group.avatar.size(), group.text_x),
            (run.level, run.avatar.left(), run.avatar.size(), run.text_x),
            "{width}"
        );
        let task = |p: &Placed| rows.rows[p.row].task.is_some();
        if !m.narrow || !task(run) {
            assert_eq!(group.rect.height(), run.rect.height(), "{width}");
        }
        let elbow = |p: &Placed| {
            l.slots.iter().filter(|(r, _)| r.width() > 0.0 && r.center().y >= p.rect.top() && r.center().y < p.rect.bottom()).map(|(r, _)| *r).next()
        };
        // Like the run, which sits at its agent's level with no connector, the Notes row has
        // no elbow: only what's under it hangs off it.
        assert_eq!((elbow(run), elbow(group)), (None, None), "{width}");
        // A note and `+ New note` sit a step further in, as the run's stages do under it, with
        // the stage's tile, text and elbow.
        assert_eq!(stage.avatar.left() - run.avatar.left(), m.step, "{width}");
        let e_stage = elbow(stage).expect("stage elbow");
        for p in placed(|r| matches!(r.kind, RowKind::Note | RowKind::NewNote)) {
            assert_eq!(p.avatar.left() - group.avatar.left(), m.step, "{width}");
            assert_eq!(
                (p.level, p.avatar.size(), p.text_x - p.avatar.left()),
                (stage.level, stage.avatar.size(), stage.text_x - stage.avatar.left()),
                "{width}"
            );
            let e = elbow(p).expect("note elbow");
            assert_eq!((e.left() - group.avatar.left(), e.width()), (e_stage.left() - run.avatar.left(), e_stage.width()), "{width}");
            // The card's last row ends at its bottom padding, so only the others' heights match.
            if (!m.narrow || !task(stage)) && rows.rows[p.row].kind != RowKind::NewNote {
                assert_eq!(p.rect.height(), stage.rect.height(), "{width}");
            }
        }
    }
}

#[test]
fn on_the_phone_every_notes_row_is_at_least_44_tall() {
    let rows = rows_with(vec![at(1, DIR)], &library());
    let l = layout(&rows, 400.0, &open_all(&rows));
    assert!(l.metrics.narrow);
    for p in &l.rows[1..] {
        assert!(p.rect.height() >= 44.0, "{:?} is {} tall", rows.rows[p.row].kind, p.rect.height());
    }
    assert_eq!(Metrics::NARROW.sub_avatar, l.rows[1].avatar.width());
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

#[test]
fn a_group_is_open_on_the_card_in_view_and_folded_on_the_others() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR), at(2, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.extend([key(1), key(2)]);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &on_screen(1));
    // Card 1: top, Notes, 3 notes and new; card 2: top and its Notes row.
    assert_eq!(shown(&pane), 6 + 2);
    let kinds: Vec<RowKind> = laid(&pane).layout.rows.iter().map(|p| laid(&pane).rows.rows[p.row].kind).collect();
    assert_eq!(kinds.iter().filter(|k| **k == RowKind::Note).count(), 3);
}

#[test]
fn folding_one_card_folds_the_folders_group_on_every_card() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR), at(2, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.extend([key(1), key(2)]);
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let group = row_key(&pane, RowKind::NotesGroup, 0);
    let at = on(&pane, group);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    assert!(pane.requests.is_empty(), "folding asks the app for nothing");
    assert_eq!(pane.notes_open.get(&Folder::local(PathBuf::from(DIR))), Some(&false));
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(shown(&pane), 4, "both cards are folded");
    // Unfold the other card's: both open.
    let other = row_key(&pane, RowKind::NotesGroup, 1);
    let at = on(&pane, other);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(shown(&pane), 6 * 2);
}

#[test]
fn clicking_a_note_or_new_note_asks_the_app_and_the_notes_row_asks_nothing() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let first = row_key(&pane, RowKind::Note, 0);
    let at = on(&pane, first);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    assert_eq!(pane.requests, vec![Request::OpenNote { folder: Folder::local(PathBuf::from(DIR)), file: "checklist.md".into() }]);
    pane.requests.clear();
    let new = row_key(&pane, RowKind::NewNote, 0);
    let at = on(&pane, new);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, at, &view);
    assert_eq!(pane.requests, vec![Request::NewNote { folder: Folder::local(PathBuf::from(DIR)) }]);
    assert_eq!(pane.selected, Some(new), "the selection moved there");
    pane.requests.clear();
    // Enter and Space do as a click does.
    pane.selected = Some(first);
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(pane.key(egui::Key::Space, egui::Modifiers::NONE));
    assert_eq!(pane.requests.len(), 2);
    assert!(pane.requests.iter().all(|r| matches!(r, Request::OpenNote { .. })));
    pane.requests.clear();
    let group = row_key(&pane, RowKind::NotesGroup, 0);
    pane.selected = Some(group);
    assert!(pane.key(egui::Key::Enter, egui::Modifiers::NONE));
    assert!(pane.requests.is_empty());
    assert_eq!(pane.notes_open.get(&Folder::local(PathBuf::from(DIR))), Some(&false));
}

#[test]
fn notes_rows_are_never_marked_as_on_screen() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &on_screen(1));
    assert_eq!(pane.view.focus, Some(key(1)));
    assert!(pane.view.drawn_glass.iter().all(|(k, _, _)| !matches!(k, AgentKey::Note(_))));
}

#[test]
fn the_open_note_has_glass_under_it() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    for _ in 0..4 {
        super::frame_library(
            &ctx,
            &mut pane,
            &agents,
            &mut time,
            vec![],
            &on_screen(1),
            &[],
            &lib,
            Some((&Folder::local(PathBuf::from(DIR)), "ideas.md")),
        );
    }
    let glassed: Vec<AgentKey> = pane.view.drawn_glass.iter().map(|g| g.0).filter(|k| matches!(k, AgentKey::Note(_))).collect();
    assert_eq!(glassed, [row_key(&pane, RowKind::Note, 1)]);
}

#[test]
fn only_a_local_agents_top_row_offers_new_note() {
    let rows = rows_with(vec![at(1, DIR), helper(2, "build", None, 2), agent(5, None)], &library());
    let offers: Vec<Option<Folder>> = rows.rows.iter().map(Row::notes_folder).collect();
    assert_eq!(offers[0], Some(Folder::local(PathBuf::from(DIR))));
    assert_eq!(offers[1], None, "a member");
    assert!(offers[2..].iter().take(5).all(Option::is_none), "the notes rows");
    assert_eq!(*offers.last().expect("rows"), None, "an agent with no folder");
    let pipe = rows_with(vec![Agent { cwd: Some(PathBuf::from(DIR)), ..pipeline(1, Status::Idle) }], &library());
    assert_eq!(pipe.rows[0].notes_folder(), None);
    assert_eq!(group_of(&rows, 0).note.as_ref().map(|n| n.folder.clone()), Some(Folder::local(PathBuf::from(DIR))));
}

#[test]
fn rows_are_made_again_when_the_notes_change_and_not_otherwise() {
    let agents = Agents::new(vec![at(1, DIR)]);
    let mut lib = Library::new();
    let mut state = crate::agents::view::ViewState::new();
    let (first, remade) = state.rows(&agents, &lib);
    assert!(remade);
    let (again, remade) = state.rows(&agents, &lib);
    assert!(!remade && Arc::ptr_eq(&first, &again));
    lib.set(Folder::local(PathBuf::from(DIR)), vec![note("a.md", "A", None, 1, 0, 0)]);
    let (changed, remade) = state.rows(&agents, &lib);
    assert!(remade);
    assert_eq!(changed.rows.len(), 4);
    let (_, remade) = state.rows(&agents, &lib);
    assert!(!remade);
}

#[test]
fn a_hosts_folder_is_shown_from_its_own_home() {
    use crate::agents::view::rows::host_tilde;
    use std::path::Path;
    assert_eq!(host_tilde(Path::new("/home/user/project")), "~/project");
    assert_eq!(host_tilde(Path::new("/home/user")), "~");
    assert_eq!(host_tilde(Path::new("/Users/user/work/demo")), "~/work/demo");
    assert_eq!(host_tilde(Path::new("/root/demo")), "~/demo");
    assert_eq!(host_tilde(Path::new("/rootless/demo")), "/rootless/demo");
    assert_eq!(host_tilde(Path::new("/srv/project")), "/srv/project");
}

#[test]
fn new_note_is_offered_only_where_the_card_has_its_notes_group() {
    // A remote card on a host not listed yet (or too old for notes): nothing to offer.
    let rows = rows_with(vec![remote_at(1, DIR)], &Library::new());
    assert_eq!(rows.new_note_folder(0), None);
    // Listed (even with no notes): offered, in the host's folder.
    let mut lib = Library::new();
    lib.set(remote_folder(DIR), vec![]);
    let rows = rows_with(vec![remote_at(1, DIR)], &lib);
    assert_eq!(rows.new_note_folder(0), Some(remote_folder(DIR)));
    // Only on the card's own top row, not on its notes rows.
    assert_eq!(rows.new_note_folder(1), None);
    // A local card always has its group.
    let rows = rows_with(vec![at(1, DIR)], &Library::new());
    assert_eq!(rows.new_note_folder(0), Some(Folder::local(PathBuf::from(DIR))));
    // A pipeline never.
    let rows = rows_with(vec![Agent { cwd: Some(PathBuf::from(DIR)), ..pipeline(1, Status::Idle) }], &Library::new());
    assert_eq!(rows.new_note_folder(0), None);
}

#[test]
fn opening_a_lone_agents_card_slides_its_notes_out_and_closing_slides_them_back() {
    let ctx = context(true);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    let view = Viewing { panes: vec![], primary: None, pinned: vec![] };
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(shown(&pane), 1, "a closed card shows its top row only");
    let top = pane.view.motion.rows.get(&key(1)).unwrap().target_y();
    let frame = |pane: &mut AgentsPane, time: &mut f64| super::frame_library(&ctx, pane, &agents, time, vec![], &view, &[], &lib, None);

    pane.toggle_team(key(1));
    frame(&mut pane, &mut time);
    let group = row_key(&pane, RowKind::NotesGroup, 0);
    let notes = pane.view.motion.rows.get(&group).unwrap();
    assert_eq!((notes.y(time - 0.05), notes.opacity(time - 0.05)), (top, 0.0), "starts under the top row, unseen");
    assert!(pane.view.motion.teams.get(time, &key(1)) < 1.0);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert_eq!(pane.view.motion.teams.get(time, &key(1)), 1.0, "the chevron has turned");
    assert_eq!(shown(&pane), 2, "the top row and the Notes row, its group folded");

    pane.toggle_team(key(1));
    frame(&mut pane, &mut time);
    frame(&mut pane, &mut time);
    let notes = pane.view.motion.rows.get(&group).unwrap();
    assert!(notes.leaving && notes.target_y() == top, "slides back under the top row");
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    assert!(pane.view.motion.rows.get(&group).is_none());
}

#[test]
fn a_cards_last_rows_highlight_keeps_off_its_bottom_edge_as_off_its_sides() {
    use crate::agents::view::paint::member_rect;
    let lone = rows_with(vec![at(1, DIR)], &library());
    let team = rows_with(vec![agent(1, None), helper(2, "build", None, 2)], &library());
    // The folded Notes row, `+ New note` under an open group, and a member: each its card's last.
    let cases = [
        (&lone, HashSet::from([key(1)]), RowKind::NotesGroup),
        (&lone, open_all(&lone), RowKind::NewNote),
        (&team, HashSet::from([key(1)]), RowKind::Sub),
    ];
    for (rows, open, kind) in cases {
        for width in [800.0, 400.0] {
            let l = layout(rows, width, &open);
            let card = l.cards[0].1;
            let last = l.rows.last().expect("rows");
            assert_eq!(rows.rows[last.row].kind, kind, "{width}");
            assert!(last.last && l.rows[..l.rows.len() - 1].iter().all(|p| !p.last), "{kind:?} {width}");
            let h = member_rect(last.rect, last.last);
            let side = h.left() - card.left();
            assert!(side > 0.0 && (card.right() - h.right() - side).abs() < 0.01, "{kind:?} {width}");
            assert!((card.bottom() - h.bottom() - side).abs() < 0.01, "{kind:?} {width}: {} under it, {side} beside it", card.bottom() - h.bottom());
        }
    }
}

/// Runs `frames` of events through the pane over `lib`; whether egui has a menu open after.
fn pointer_frames(
    ctx: &egui::Context,
    pane: &mut AgentsPane,
    agents: &Agents,
    lib: &Library,
    time: &mut f64,
    viewing: &Viewing,
    frames: Vec<Vec<egui::Event>>,
) -> bool {
    for events in frames {
        super::frame_library(ctx, pane, agents, time, events, viewing, &[], lib, None);
    }
    egui::Popup::is_any_open(ctx)
}

/// A right click at `at`; whether a menu is open after it.
fn right_click(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, at: Pos2, viewing: &Viewing) -> bool {
    let press = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE };
    pointer_frames(
        ctx,
        pane,
        agents,
        lib,
        time,
        viewing,
        vec![vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![], vec![]],
    )
}

/// A finger held at `at` for a second and lifted; whether a menu is open after it.
fn long_touch(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, at: Pos2, viewing: &Viewing) -> bool {
    use egui::{Event, PointerButton, TouchPhase};
    let touch = |phase| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: at, force: None };
    let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let mut frames = vec![vec![touch(TouchPhase::Start), Event::PointerMoved(at), button(true)]];
    frames.extend((0..20).map(|_| vec![touch(TouchPhase::Move), Event::PointerMoved(at)]));
    frames.push(vec![touch(TouchPhase::End), button(false)]);
    frames.push(vec![]);
    frames.push(vec![]);
    pointer_frames(ctx, pane, agents, lib, time, viewing, frames)
}

/// Where the ⋮ on the row of `key` is: the Notes row's chevron's place.
fn more_at(pane: &AgentsPane, key: AgentKey) -> Pos2 {
    let l = laid(pane);
    let at = l.layout.rows.iter().find(|p| l.rows.rows[p.row].key() == key).expect("shown");
    let r = pane.targets.iter().find(|(t, _)| *t == Target::Row(key)).expect("a stop").1;
    let r = r.translate(Vec2::new(0.0, pane.view.inset - pane.scroll.pos));
    Pos2::new(r.right() - l.layout.metrics.pad - 6.0, r.top() + at.avatar.center().y - at.rect.top())
}

/// The Delete item of the menu under the ⋮ at `more`, clicked.
fn click_delete(ctx: &egui::Context, pane: &mut AgentsPane, agents: &Agents, lib: &Library, time: &mut f64, more: Pos2, viewing: &Viewing) {
    click_at(ctx, pane, agents, lib, time, more + Vec2::new(-50.0, 35.0), viewing);
}

fn title_of(pane: &AgentsPane, key: AgentKey) -> String {
    laid(pane).rows.rows.iter().find(|r| r.key() == key).map(|r| r.name.clone()).expect("a row")
}

/// An open card over the library, settled.
fn noted() -> (egui::Context, Library, Agents, AgentsPane, f64, Viewing) {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    (ctx, lib, agents, pane, time, view)
}

/// What deleting the library's second note asks for.
fn delete_ideas(pane: &AgentsPane, note: AgentKey) -> Request {
    Request::DeleteNote {
        folder: Folder::local(PathBuf::from(DIR)),
        file: "ideas.md".into(),
        title: title_of(pane, note),
        identity: identity(2000, Some(Author::Agent { name: "builder".into(), cli: None })),
    }
}

#[test]
fn clicking_the_more_button_opens_a_menu_whose_delete_deletes_the_note() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 1);
    let more = more_at(&pane, note);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert!(egui::Popup::is_any_open(&ctx), "a menu opens");
    assert_eq!(pane.selected, Some(note), "the row is selected");
    assert!(pane.requests.is_empty(), "it doesn't open the note");
    click_delete(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert_eq!(pane.requests, vec![delete_ideas(&pane, note)]);
    assert!(!egui::Popup::is_any_open(&ctx));
}

#[test]
fn clicking_the_more_button_again_closes_the_menu() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let more = more_at(&pane, row_key(&pane, RowKind::Note, 1));
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    click_at(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert!(!egui::Popup::is_any_open(&ctx));
    assert!(pane.requests.is_empty());
}

#[test]
fn a_tap_on_the_more_button_opens_the_menu() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 1);
    let more = more_at(&pane, note);
    let touch = |phase| egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(0), phase, pos: more, force: None };
    let button = |pressed| egui::Event::PointerButton { pos: more, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    let frames = vec![
        vec![touch(egui::TouchPhase::Start), egui::Event::PointerMoved(more), button(true)],
        vec![touch(egui::TouchPhase::End), button(false), egui::Event::PointerGone],
        vec![],
        vec![],
    ];
    assert!(pointer_frames(&ctx, &mut pane, &agents, &lib, &mut time, &view, frames));
    assert_eq!(pane.selected, Some(note));
    assert!(pane.requests.is_empty());
    click_delete(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert_eq!(pane.requests, vec![delete_ideas(&pane, note)]);
}

#[test]
fn right_clicking_a_note_selects_it_and_its_menu_deletes_it() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 1);
    let spot = on(&pane, note);
    assert!(right_click(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "a menu opens");
    assert_eq!(pane.selected, Some(note), "the row is selected");
    assert!(pane.requests.is_empty(), "opening it asks for nothing");
    let more = more_at(&pane, note);
    click_delete(&ctx, &mut pane, &agents, &lib, &mut time, more, &view);
    assert_eq!(pane.requests, vec![delete_ideas(&pane, note)]);
    assert_eq!(title_of(&pane, note), "Wave ideas");
}

#[test]
fn a_long_touch_on_a_note_opens_no_menu() {
    let (ctx, lib, agents, mut pane, mut time, view) = noted();
    let note = row_key(&pane, RowKind::Note, 0);
    for spot in [on(&pane, note), more_at(&pane, note)] {
        assert!(!long_touch(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "{spot:?}");
        assert!(pane.requests.is_empty(), "{:?}", pane.requests);
    }
}

#[test]
fn the_more_button_sits_where_the_notes_rows_chevron_does() {
    let (ctx, _, _, pane, _, view) = noted();
    let l = laid(&pane);
    let theme = Theme::from_config(&crate::config::Config::default());
    // Each row's kind, its rect and tile, and what it takes clicks on.
    let mut drawn = Vec::new();
    let _ = ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let f = Frame {
                base: PaneFrame { ui, theme: &theme, pane: 1, clip: ui.max_rect(), focused: true },
                viewing: &view,
                now: Instant::now(),
                time: 0.0,
                pulse: 0.0,
                animate: false,
            };
            for placed in &l.layout.rows {
                let r = &l.rows.rows[placed.row];
                if matches!(r.kind, RowKind::Note | RowKind::NotesGroup | RowKind::NewNote) {
                    let look = RowLook { open: (r.kind == RowKind::NotesGroup).then_some(1.0), ..Default::default() };
                    let hits = paint::row(&f, ui.painter(), placed, r, &l.layout.metrics, &look);
                    drawn.push((r.kind, placed.rect, placed.avatar, hits));
                }
            }
        });
    });
    let (_, group, _, hits) = drawn.iter().find(|d| d.0 == RowKind::NotesGroup).expect("the Notes row");
    let chevron = hits.chevron.expect("a chevron");
    assert_eq!(hits.more, None);
    assert!(drawn.iter().filter(|d| d.0 == RowKind::NewNote).all(|d| d.3.more.is_none()));
    let notes: Vec<_> = drawn.iter().filter(|d| d.0 == RowKind::Note).collect();
    assert_eq!(notes.len(), 3);
    for (_, rect, avatar, hits) in notes {
        let more = hits.more.expect("a ⋮");
        assert_eq!(more.size(), chevron.size());
        assert!((rect.right() - more.center().x - (group.right() - chevron.center().x)).abs() < 0.01);
        assert!((more.center().y - avatar.center().y).abs() < 0.01);
    }
}

#[test]
fn the_new_note_and_notes_rows_have_no_menu() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    for kind in [RowKind::NewNote, RowKind::NotesGroup] {
        let spot = on(&pane, row_key(&pane, kind, 0));
        assert!(!right_click(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "{kind:?}");
        assert!(!long_touch(&ctx, &mut pane, &agents, &lib, &mut time, spot, &view), "{kind:?}");
    }
}

#[test]
fn delete_on_a_selected_note_row_asks_to_delete_it_and_on_other_rows_to_stop_them() {
    let ctx = context(false);
    let lib = library();
    let agents = Agents::new(vec![at(1, DIR)]);
    let (mut pane, mut time) = (AgentsPane::new(), 0.0);
    pane.expanded.insert(key(1));
    let view = on_screen(1);
    settle(&ctx, &mut pane, &agents, &lib, &mut time, &view);
    let note = row_key(&pane, RowKind::Note, 2);
    pane.selected = Some(note);
    assert!(pane.key(egui::Key::Delete, egui::Modifiers::NONE));
    assert_eq!(
        pane.requests,
        vec![Request::DeleteNote {
            folder: Folder::local(PathBuf::from(DIR)),
            file: "loose.md".into(),
            title: "Loose".into(),
            identity: identity(1000, None)
        }]
    );
    pane.requests.clear();
    pane.selected = Some(key(1));
    assert!(pane.key(egui::Key::Delete, egui::Modifiers::NONE));
    assert_eq!(pane.requests, vec![Request::Dismiss(key(1))]);
}
