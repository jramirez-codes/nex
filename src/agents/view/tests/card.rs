//! What a card works out once per list, and regrouping when the list changes.

use super::*;

#[test]
fn a_frame_shares_the_trackers_agents_and_regroups_only_when_they_change() {
    use crate::agents::model::{Probe, Tracker};
    let ctx = egui::Context::default();
    crate::render::fonts::install(&ctx, &crate::config::Config::default());
    crate::ui::glide::set_animations(&ctx, false);
    let at = Instant::now();
    let probe = |pane: u64, parent: Option<u64>, status: Status| Probe {
        pane: key(pane),
        tab: Some(0),
        kind: AgentKind::CLAUDE,
        title: format!("task {pane}"),
        mark: None,
        cwd: None,
        session_name: None,
        session_status: None,
        attention: false,
        last_output: at,
        last_input: at,
        source: Source::Local,
        reported: Some(status),
        team: Team { parent: parent.map(key), role: None, started: pane, sub: false },
    };
    let probes = |second: Status| vec![probe(1, None, Status::Idle), probe(2, Some(1), Status::Idle), probe(3, None, second)];
    let mut tracker = Tracker::default();
    tracker.update(probes(Status::Idle), at);
    let mut pane = AgentsPane::new();
    let mut time = 0.0;
    let teams = |pane: &AgentsPane| Arc::clone(&pane.view.grouped.as_ref().expect("painted").cards);

    frame(&ctx, &mut pane, tracker.agents(), &mut time, vec![]);
    let first = teams(&pane);
    assert_eq!(first.iter().map(|c| (num(c.key()), c.group.members.len())).collect::<Vec<_>>(), [(1, 1), (3, 0)]);
    // Nothing is copied on the way to the screen: the cards hold the tracker's agents.
    let tracked = |tracker: &Tracker, pane: u64| Arc::clone(tracker.agents().iter().find(|a| a.pane == key(pane)).unwrap());
    assert!(Arc::ptr_eq(&first[0].group.lead, &tracked(&tracker, 1)) && Arc::ptr_eq(&first[0].group.members[0].agent, &tracked(&tracker, 2)));
    assert!(Arc::ptr_eq(&pane.view.motion.cards[&key(3)].agent, &tracked(&tracker, 3)));
    assert!(Arc::ptr_eq(&pane.view.cards[&key(1)], &first[0]));

    // More frames, and polls that find the agents as they were: the same teams.
    for _ in 0..3 {
        frame(&ctx, &mut pane, tracker.agents(), &mut time, vec![]);
        tracker.update(probes(Status::Idle), at + Duration::from_secs(1));
    }
    frame(&ctx, &mut pane, tracker.agents(), &mut time, vec![]);
    assert!(Arc::ptr_eq(&first, &teams(&pane)), "not made again while nothing changed");
    assert!(Arc::ptr_eq(&pane.view.motion.cards[&key(3)].agent, &tracked(&tracker, 3)));

    // An agent starts working: made again, from the new list.
    tracker.update(probes(Status::Working), at + Duration::from_secs(2));
    frame(&ctx, &mut pane, tracker.agents(), &mut time, vec![]);
    let second = teams(&pane);
    assert!(!Arc::ptr_eq(&first, &second));
    assert_eq!(second.iter().map(|c| (num(c.key()), c.group.lead.status)).collect::<Vec<_>>(), [(3, Status::Working), (1, Status::Idle)]);
}

/// A card's words, worked out once with it, are what the text functions say: its header,
/// a closed team's capsules, each helper's tag, folder and parent, and how a pipeline stands.
#[test]
fn a_card_works_out_what_it_shows_once_as_the_text_says() {
    use crate::agents::view::card::{Card, Parent};
    let mut agents = vec![
        agent(1, None),
        helper(2, "build", Some("build"), 10),
        helper(3, "build-2", Some("build"), 20),
        helper(4, "rev", Some("review"), 30),
        sub(5, Some("Explore"), 40),
    ];
    let mut pipe = agent(6, Some(1));
    pipe.kind = AgentKind::Pipeline;
    pipe.name = "feature".into();
    let mut stage = agent(7, Some(6));
    stage.team.role = Some("build".into());
    stage.status = Status::Working;
    let mut done = agent(8, Some(6));
    done.team.role = Some("merge".into());
    done.status = Status::Done;
    agents.extend([pipe, stage, done]);
    agents[1].cwd = Some("/w/nex-build".into());
    let teams = groups(&Agents::new(agents));
    let g = &teams[0];
    let card = Card::new(Arc::clone(g));

    let direct = header_text(&g.lead, Some(&g.size()));
    assert_eq!(
        (card.header.title.as_str(), card.header.detail.as_str(), card.header.counts.is_none()),
        (direct.title.as_str(), direct.detail.as_str(), true)
    );
    let tags = member_tags(g);
    let siblings: Vec<&Agent> = g.members.iter().map(|m| &*m.agent).filter(|a| a.team.parent == Some(key(1))).collect();
    for (i, m) in g.members.iter().enumerate() {
        assert_eq!(card.members[i].tag, tags[i]);
        assert_eq!(card.members[i].detail, member_detail(&m.agent));
        assert_eq!(card.member_index(m.agent.pane), Some(i));
        if m.agent.team.parent == Some(key(1)) {
            assert_eq!(tags[i], member_tag(&m.agent, &siblings), "a whole team tagged at once tags each as alone");
            assert_eq!(card.members[i].parent, Some(Parent::Lead));
        }
    }
    let at = |pane| card.member_index(key(pane)).unwrap();
    assert_eq!(card.members[at(7)].parent, Some(Parent::Member(at(6))));
    assert_eq!(card.parent(at(7)).map(|a| a.pane), Some(key(6)));
    assert_eq!(card.members[at(2)].detail, "nex-build");
    let words: Vec<&str> = card.labels.iter().map(String::as_str).collect();
    assert_eq!(words.len(), g.strip().len());
    assert!(words.contains(&"feature:") && words.contains(&"Build") && words.contains(&"Explore"));
    assert_eq!(card.branches, g.branches());
    assert_eq!(card.pipeline, None, "the lead is no pipeline");
    let nested: Vec<_> = card.nested.iter().map(|n| (n.member, n.stages.clone(), n.state)).collect();
    assert_eq!(nested, [(at(6), vec![at(8), at(7)], (0.5, Status::Done, true))], "its stages by status, the done one first");
    assert!(card.breathes, "a stage is at work");
    assert_eq!(card.show_all, "Show All 7");

    // A pipeline's own card: its counts after its name, and how its stages stand.
    let mut p = agent(10, None);
    p.kind = AgentKind::Pipeline;
    p.name = "feature".into();
    p.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 started"));
    let stages = (11..13).map(|pane| Agent { status: Status::Done, ..agent(pane, Some(10)) });
    let teams = groups(&Agents::new(std::iter::once(p).chain(stages).collect()));
    let card = Card::new(Arc::clone(&teams[0]));
    assert_eq!(card.header.counts.as_deref(), Some(" \u{00b7} 2 building"));
    assert_eq!(card.pipeline, Some((1.0, Status::Done, false)));
    assert!(!card.breathes);
}
