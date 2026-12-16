//! What cards, rows and capsules say: tags, details and headers.

use super::*;

#[test]
fn a_reorder_leaves_the_helpers_tags_as_they_were() {
    let mut agents = vec![
        agent(1, None),
        helper(2, "anna", Some("build"), 10),
        helper(3, "ben", Some("build"), 20),
        helper(4, "cy", Some("build"), 30),
        helper(5, "merge", Some("merge"), 40),
    ];
    let tags = |agents: &[Agent]| {
        let g = &groups(&Agents::new(agents.to_vec()))[0];
        g.members.iter().zip(member_tags(g)).map(|(m, tag)| (num(m.agent.pane), tag)).collect::<Vec<_>>()
    };
    let before = tags(&agents);
    assert_eq!(before, [(2, "Build-01".to_string()), (3, "Build-02".into()), (4, "Build-03".into()), (5, "Merge-01".into())]);
    // The last builder finishes and the first goes to work: the rows change places,
    // each helper keeps its tag.
    agents[3].status = Status::Done;
    agents[1].status = Status::Working;
    let after = tags(&agents);
    assert_eq!(after.iter().map(|(p, _)| *p).collect::<Vec<_>>(), [4, 2, 3, 5]);
    let mut sorted = after.clone();
    sorted.sort();
    assert_eq!(sorted, before);
}

#[test]
fn a_card_says_which_folder_its_agent_works_in_not_which_host() {
    let mut a = agent(1, None);
    assert_eq!(card_detail(&a, None), "Claude Code", "no folder: what it is");
    a.cwd = Some("/home/me/.nex/worktrees/nex-feature-build-17".into());
    a.tab = Some(1);
    assert_eq!(card_detail(&a, None), "nex-feature-build-17 · Tab 2");
    assert_eq!(card_detail(&a, Some("2 helpers")), "nex-feature-build-17 · 2 helpers · Tab 2");

    // On an ssh host: its folder (already shortened with the host's home), not the host.
    let target = crate::remote::SshTarget { opts: vec![], destination: "build-box".into() };
    a.source = Source::Remote { host: "build-box".into(), target, session: "s1".into(), pane: None, asleep: false };
    a.tab = None;
    a.cwd = Some("~/Documents/nex".into());
    let detail = card_detail(&a, None);
    assert_eq!(detail, "nex · Detached");
    assert!(!detail.contains("build-box"));
    let target = crate::remote::SshTarget { opts: vec![], destination: "build-box".into() };
    let asleep = Agent { source: Source::Remote { host: "build-box".into(), target, session: "s1".into(), pane: None, asleep: true }, ..a.clone() };
    assert_eq!(card_detail(&asleep, None), "nex · Asleep");
    assert!(asleep.asleep() && !a.asleep());
    a.cwd = Some("~".into());
    assert_eq!(card_detail(&a, Some("1 helper")), "~ · 1 helper");
}

#[test]
fn a_helper_row_says_which_folder_it_works_in() {
    let mut a = agent(2, Some(1));
    assert_eq!(member_detail(&a), "Claude Code");
    a.cwd = Some("/srv/nex-wt-review".into());
    assert_eq!(member_detail(&a), "nex-wt-review");
    a.team.role = Some("review".into());
    a.task = Some("Read the diff".into());
    assert_eq!(member_detail(&a), "nex-wt-review", "the folder alone: its task is on the line above");
    // A sub-agent's is its agent's folder, as a stage's is: its tag says its type.
    a.team.sub = true;
    a.team.role = Some("Explore".into());
    assert_eq!(member_detail(&a), "nex-wt-review");
}

#[test]
fn helpers_go_by_a_tag_their_role_or_name_and_a_number() {
    // Its role (a pipeline's stage) is the word; without one, its session's name.
    let build = helper(2, "build", Some("build"), 10);
    assert_eq!((member_word(&build), member_tag(&build, &[])), ("Build".into(), "Build-01".into()));
    let checker = helper(3, "checker", None, 20);
    assert_eq!(member_tag(&checker, &[&build, &checker]), "Checker-01");
    let reviewer = helper(4, "rev", Some("reviewer"), 30);
    assert_eq!(member_tag(&reviewer, &[&build, &checker, &reviewer]), "Reviewer-01", "the role, not the name");
    let mut blank = helper(5, "docs", Some(" "), 40);
    assert_eq!(member_tag(&blank, &[]), "Docs-01", "an empty role is no role");

    // Once its title holds a task its card goes by that, but it's still the same helper.
    blank.name = "Write the changelog".into();
    blank.task = Some(blank.name.clone());
    assert_eq!(member_tag(&blank, &[]), "Docs-01");

    // The number nex-host gave a second one of the same name is its number.
    let second = helper(6, "build-2", Some("build"), 5);
    assert_eq!(member_tag(&second, &[&build, &second]), "Build-02", "though it started first");
    assert_eq!(member_tag(&helper(7, "build-12", None, 0), &[]), "Build-12");
    assert_eq!(member_tag(&helper(8, "build-123", None, 0), &[]), "Build-123", "two digits at least");
    assert_eq!(member_tag(&helper(9, "build-a", None, 0), &[]), "Build-a-01", "only a number is one");
    assert_eq!(numbered("-2"), ("-2", None));

    // Without one: its place among the siblings with the same word, as they started
    // (the same moment: by card).
    let revs = [helper(10, "anna", Some("reviewer"), 30), helper(11, "ben", Some("reviewer"), 10), helper(12, "cy", Some("reviewer"), 30)];
    let all: Vec<&Agent> = revs.iter().chain([&build, &checker]).collect();
    let tags: Vec<String> = revs.iter().map(|a| member_tag(a, &all)).collect();
    assert_eq!(tags, ["Reviewer-02", "Reviewer-01", "Reviewer-03"]);
    assert_eq!(member_tag(&checker, &all), "Checker-01", "other words don't count");
}

#[test]
fn sub_agents_are_tagged_by_their_type() {
    let lead_session = {
        // A sub-agent has no session of its own, whatever its agent's is called.
        let mut s = sub(20, Some("Explore"), 10);
        s.session = None;
        s
    };
    let (second, plain, other) = (sub(21, Some("Explore"), 20), sub(22, None, 30), sub(23, Some("general-purpose"), 5));
    let all = [&lead_session, &second, &plain, &other];
    assert_eq!(all.map(|a| member_tag(a, &all)), ["Explore-01", "Explore-02", "Sub-01", "General-purpose-01"]);
    assert_eq!(member_word(&plain), "Sub");
}

#[test]
fn a_helper_row_is_its_tag_then_the_task_in_its_title() {
    let mut lead = agent(1, None);
    lead.kind = AgentKind::Pipeline;
    let mut build = helper(2, "build", Some("build"), 10);
    let mut second = helper(3, "build-2", Some("build"), 20);
    let merge = helper(4, "merge", Some("merge"), 30);
    // A stage's own sub-agents are numbered among themselves.
    let mut explore = sub(5, Some("Explore"), 15);
    explore.team.parent = Some(key(2));
    build.cwd = Some("/home/me/.nex/worktrees/nex-feature-build-17".into());
    second.name = "Fix the login redirect".into();
    second.task = Some(second.name.clone());
    let agents = vec![lead, build, second, merge, explore];
    let g = &groups(&Agents::new(agents))[0];
    let rows: Vec<(String, Option<&str>, String)> =
        g.members.iter().zip(member_tags(g)).map(|(m, tag)| (tag, member_task(&m.agent), member_detail(&m.agent))).collect();
    let row = |tag: &str, task: Option<&'static str>, detail: &str| (tag.to_string(), task, detail.to_string());
    assert_eq!(
        rows,
        [
            row("Build-01", None, "nex-feature-build-17"),
            row("Explore-01", Some("Find where titles are set"), "Claude Code"),
            row("Build-02", Some("Fix the login redirect"), "Claude Code"),
            row("Merge-01", None, "Claude Code"),
        ],
        "the tag alone until it has a task"
    );
    // The closed card's capsules say the same words.
    let words: Vec<String> = g.strip().iter().filter_map(|s| s.agent()).map(member_word).collect();
    assert_eq!(words, ["Build", "Build", "Merge"]);

    // The task follows the title as the agent retitles its terminal.
    let mut a = helper(2, "build", Some("build"), 10);
    a.task = Some("Run the tests".into());
    assert_eq!(member_task(&a), Some("Run the tests"));
    // A pipeline among an agent's helpers: how its run stands.
    a.kind = AgentKind::Pipeline;
    a.task = Some("2 building · 1 merged — ✓ build approved".into());
    assert_eq!(member_task(&a), Some("2 building · 1 merged"));
    a.task = Some(" — ✗ stopped".into());
    assert_eq!(member_task(&a), None);
}

#[test]
fn a_pipelines_header_says_how_its_run_stands() {
    let mut a = agent(1, None);
    a.kind = AgentKind::Pipeline;
    a.name = "feature".into();
    a.cwd = Some("~/Documents/nex".into());
    let text = |a: &Agent| {
        let h = header_text(a, Some("2 stages"));
        (h.title, h.counts, h.detail)
    };
    // An older nex-host sets no title: the card as it was.
    assert_eq!(text(&a), ("feature".into(), None, "nex · 2 stages".into()));

    a.task = Some("2 building · 1 in review · 3 merged — ✓ build (PR 7) approved: merged".into());
    assert_eq!(
        text(&a),
        ("Feature".into(), Some("2 building · 1 in review · 3 merged".into()), "✓ build (PR 7) approved: merged · nex · 2 stages".into())
    );
    a.task = Some("stage 2 of 3: review".into());
    assert_eq!(text(&a), ("Feature".into(), Some("stage 2 of 3: review".into()), "nex · 2 stages".into()), "nothing has happened yet");
    a.task = Some(" — ✗ stopped: no plan".into());
    assert_eq!(text(&a), ("Feature".into(), None, "✗ stopped: no plan · nex · 2 stages".into()));

    // Any other agent's title is its task, and already its name.
    a.kind = AgentKind::CLAUDE;
    a.name = "Fix it — properly".into();
    a.task = Some(a.name.clone());
    assert_eq!(text(&a), ("Fix it — properly".into(), None, "nex · 2 stages".into()));
}
