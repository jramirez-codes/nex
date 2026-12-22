//! Where the Notes group's rows go.

use super::*;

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
