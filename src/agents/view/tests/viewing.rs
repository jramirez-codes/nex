//! What's on screen, and teams opening for it.

use super::*;
use crate::agents::view::rows::Rows;
use crate::agents::view::state::viewing::teams_to_open;

fn rows(agents: Vec<Agent>) -> Rows {
    Rows::new(&Agents::new(agents), &Library::new())
}

/// Looking at `pane` only.
fn on(pane: u64) -> Viewing {
    Viewing { panes: vec![pane], primary: Some(pane), pinned: vec![] }
}

/// Agent 1 with helpers 2 and 3, and agent 9 on its own. Each is in its own pane.
fn team() -> Rows {
    rows(vec![agent(1, None), helper(2, "build", None, 2), helper(3, "test", None, 3), agent(9, None)])
}

#[test]
fn a_member_coming_into_view_opens_its_team_once() {
    let r = team();
    let none = Viewing::default();
    assert_eq!(teams_to_open(&on(3), &none, &r), [key(1)]);
    assert_eq!(teams_to_open(&Viewing { panes: vec![2, 3], primary: Some(2), pinned: vec![] }, &none, &r), [key(1)], "once, whatever comes in");
    assert_eq!(teams_to_open(&on(3), &on(3), &r), Vec::<AgentKey>::new(), "unchanged, a team you closed stays closed");
    assert_eq!(teams_to_open(&on(3), &on(2), &r), [key(1)], "a different member");
    assert_eq!(
        teams_to_open(&on(2), &Viewing { panes: vec![2, 3], primary: Some(3), pinned: vec![] }, &r),
        Vec::<AgentKey>::new(),
        "2 was in view already"
    );
    assert_eq!(teams_to_open(&on(9), &none, &r), Vec::<AgentKey>::new(), "an agent with no team");
}

#[test]
fn the_top_row_coming_into_view_opens_nothing() {
    assert_eq!(teams_to_open(&on(1), &Viewing::default(), &team()), Vec::<AgentKey>::new());
}

#[test]
fn a_member_shown_in_its_parents_pane_doesnt() {
    // Sub-agent 4 of agent 1 has no tab of its own: it's seen in 1's pane.
    let mut sub4 = sub(4, None, 4);
    sub4.source = Source::Sub { lead: key(1), id: "x".into(), pane: Some(1) };
    let r = rows(vec![agent(1, None), sub4.clone()]);
    assert_eq!(teams_to_open(&on(1), &Viewing::default(), &r), Vec::<AgentKey>::new());
    // With a tab of its own, coming into view opens the team.
    sub4.source = Source::Sub { lead: key(1), id: "x".into(), pane: Some(9) };
    let r = rows(vec![agent(1, None), sub4]);
    assert_eq!(teams_to_open(&on(9), &Viewing::default(), &r), [key(1)]);
}
