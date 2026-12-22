//! Which cards get a Notes group, what its rows say, and when they're made again.

use super::*;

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
