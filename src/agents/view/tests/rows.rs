//! What the list's rows show, worked out once per list.

use std::path::PathBuf;

use super::*;
use crate::agents::view::rows::{Badge, Meta, Row, RowKind, Rows, Section};

fn rows(agents: Vec<Agent>) -> Rows {
    Rows::new(&Agents::new(agents), &Library::new())
}

fn row(rows: &Rows, pane: u64) -> &Row {
    &rows.rows[rows.find(key(pane)).expect("a row")]
}

/// A stage of pipeline 1 with `role` (and its name).
fn stage(pane: u64, role: &str, status: Status) -> Agent {
    let mut a = agent(pane, Some(1));
    a.name = role.into();
    a.status = status;
    a.team.role = Some(role.into());
    a
}

/// Pipeline 1 saying how its run stands (`title`).
fn run(title: &str) -> Agent {
    Agent { task: Some(title.into()), name: "feature".into(), ..pipeline(1, Status::Working) }
}

fn badges(r: &Rows) -> Vec<(u64, Badge)> {
    r.rows.iter().map(|x| (num(x.key()), x.badge)).collect()
}

#[test]
fn a_pipelines_team_has_its_tree_from_the_groups_branches() {
    // Stage 3 is working so it's listed before the idle stage 2; its sub-agent (4) and
    // a helper it started (5) hang off it.
    let mut sub4 = sub(4, Some("Explore"), 4);
    sub4.team.parent = Some(key(3));
    let r = rows(vec![pipeline(1, Status::Working), stage(2, "plan", Status::Idle), stage(3, "build", Status::Working), sub4, agent(5, Some(3))]);
    assert_eq!(r.teams.len(), 1);
    assert_eq!(r.teams[0].rows, 0..5);
    let (pipe, member) = (RowKind::Pipeline, RowKind::Sub);
    let got: Vec<_> = r.rows.iter().map(|x| (num(x.key()), x.kind, x.parent, x.level, x.linked, x.last)).collect();
    assert_eq!(
        got,
        vec![
            (1, pipe, None, 0, false, false),
            (3, member, Some(0), 1, true, false),
            (4, member, Some(1), 2, true, false),
            (5, member, Some(1), 2, true, true),
            (2, member, Some(0), 1, true, true),
        ]
    );
    assert!(r.rows.iter().all(|x| x.team == 0));
}

#[test]
fn sections_come_pipelines_first_then_by_status_with_empty_ones_left_out() {
    let r = rows(vec![
        pipeline(1, Status::Working),
        stage(2, "plan", Status::Idle),
        Agent { status: Status::Done, ..agent(3, None) },
        Agent { status: Status::NeedsYou, ..agent(4, None) },
        agent(5, None),
        agent(6, Some(5)),
    ]);
    let titles: Vec<(&str, usize)> = r.sections.iter().map(|(s, teams)| (s.title(), teams.len())).collect();
    assert_eq!(titles, [("Pipelines", 1), ("Needs you", 1), ("Done", 1), ("Idle", 1)], "Idle last");
    assert_eq!(r.sections[0].0, Section::Pipelines);
    let team_of_5 = r.team_of(r.find(key(6)).unwrap());
    assert_eq!((team_of_5.key, team_of_5.rows.len(), team_of_5.is_team()), (key(5), 2, true));
    assert!(!r.team_of(r.find(key(3)).unwrap()).is_team());
    assert!(rows(vec![]).sections.is_empty() && rows(vec![]).rows.is_empty() && rows(vec![]).counts.is_empty());
}

#[test]
fn badges_follow_status_and_a_stage_in_review_is_purple() {
    // The merge stage finished before the builder reported (it's the latest to finish).
    let early = std::time::Instant::now();
    let list = |title: &str| {
        vec![
            run(title),
            stage(2, "build", Status::Idle),
            stage(3, "build", Status::Working),
            Agent { finished: early, ..stage(4, "merge", Status::Done) },
        ]
    };
    let r = rows(list("2 building · 1 in review"));
    assert_eq!(badges(&r), [(1, Badge::Working), (4, Badge::Done), (3, Badge::Working), (2, Badge::InReview)]);
    let r = rows(list("2 building"));
    assert_eq!(row(&r, 2).badge, Badge::Idle, "not while nothing is in review");
    // Only a pipeline's own stages, not a helper a stage started or a standalone agent.
    let mut helper_of_stage = agent(5, Some(2));
    helper_of_stage.status = Status::Idle;
    let mut agents = list("1 in review");
    agents.push(helper_of_stage);
    assert_eq!(row(&rows(agents), 5).badge, Badge::Idle);
    let top = |status| row(&rows(vec![Agent { status, ..agent(1, None) }]), 1).badge;
    assert_eq!([Status::NeedsYou, Status::Working, Status::Done, Status::Idle].map(top), [Badge::NeedsYou, Badge::Working, Badge::Done, Badge::Idle]);
}

#[test]
fn a_teams_top_row_has_the_teams_status() {
    let r = rows(vec![agent(1, None), Agent { status: Status::NeedsYou, ..agent(2, Some(1)) }]);
    assert_eq!(badges(&r), [(1, Badge::NeedsYou), (2, Badge::NeedsYou)]);
    assert_eq!(r.sections[0].0, Section::Status(Status::NeedsYou));
}

#[test]
fn rows_have_the_names_their_kind_calls_for() {
    let r = rows(vec![
        agent(1, None),
        helper(2, "build-2", Some("build"), 2),
        Agent { session: None, ..helper(3, "x", None, 3) },
        Agent { session: Some(String::new()), name: "named".into(), ..helper(6, "x", None, 6) },
        sub(4, Some(" Explore "), 4),
        sub(5, None, 5),
    ]);
    let names: Vec<(u64, &str)> = r.rows.iter().map(|x| (num(x.key()), x.name.as_str())).collect();
    assert_eq!(names, [(1, "a1"), (2, "build-2"), (3, "x"), (4, "Explore"), (5, "sub-agent"), (6, "named")]);
}

#[test]
fn tasks_are_the_pipelines_event_or_counts_else_the_trimmed_title() {
    let mut p = run("2 building \u{00b7} 1 in review \u{00b7} build-2 finished");
    let task = |a: Agent| row(&rows(vec![a]), 1).task.clone();
    let (counts, event) = nex_host::proto::split_pipeline_title(p.task.as_deref().unwrap());
    let (counts, event) = (counts.to_string(), event.to_string());
    assert_eq!(task(p.clone()), Some(event).filter(|e| !e.is_empty()).or(Some(counts.clone())));
    p.task = Some(nex_host::proto::pipeline_title("2 building", ""));
    assert_eq!(task(p.clone()), Some("2 building".into()), "no event: how it stands");
    p.task = Some(nex_host::proto::pipeline_title("2 building", "build-2 finished"));
    assert_eq!(task(p.clone()), Some("build-2 finished".into()));
    p.task = None;
    assert_eq!(task(p), None);
    let plain = |t: Option<&str>| task(Agent { task: t.map(Into::into), ..agent(1, None) });
    // An agent with none has nothing for line 2: its name is on line 1, once.
    assert_eq!((plain(Some("  fix the build \n")), plain(Some("   ")), plain(None)), (Some("fix the build".into()), None, None));
}

fn at(path: &str, a: Agent) -> Agent {
    Agent { cwd: Some(PathBuf::from(path)), ..a }
}

#[test]
fn meta_lines_say_where_an_agent_is() {
    let p = Agent { tab: Some(0), ..at("/home/u/code/nex", run("")) };
    let mut agents = vec![agent(2, None), p];
    agents[0].team.parent = None;
    let r = rows(agents.clone());
    assert_eq!(row(&r, 1).meta, [Meta::Text("nex".into()), Meta::Shell, Meta::Tab(0)]);
    // A plain agent: its kind, its folder, its tab.
    assert_eq!(row(&r, 2).meta, [Meta::Text("claude".into())]);
    let tabbed = Agent { tab: Some(2), ..at("/home/u/code/nex", agent(1, None)) };
    assert_eq!(row(&rows(vec![tabbed]), 1).meta, [Meta::Text("claude".into()), Meta::Text("nex".into()), Meta::Tab(2)]);
    let codex = Agent { kind: AgentKind::CODEX, ..agent(1, None) };
    assert_eq!(row(&rows(vec![codex]), 1).meta, [Meta::Text("codex".into())]);
}

#[test]
fn a_worktree_is_named_short_with_its_path() {
    let path = "/home/u/.nex/worktrees/todo-demo-stats-1797688102";
    let stats = Agent { session: Some("stats".into()), ..at(path, agent(1, None)) };
    let worktree = |a: Agent| row(&rows(vec![a]), 1).meta[1].clone();
    assert_eq!(worktree(stats), Meta::Worktree { short: "stats".into(), path: path.into() });
    let plain = at("/home/u/.nex/worktrees/tab-restore-17", agent(1, None));
    assert_eq!(worktree(plain.clone()), Meta::Worktree { short: "tab-restore".into(), path: "/home/u/.nex/worktrees/tab-restore-17".into() });
    let mut roled = at(path, agent(1, None));
    roled.team.role = Some("demo-stats".into());
    assert!(matches!(worktree(roled), Meta::Worktree { short, .. } if short == "demo-stats"));
    // Not a worktree: the folder.
    assert_eq!(worktree(at("/home/u/code/nex-17", agent(1, None))), Meta::Text("nex-17".into()));
}

#[test]
fn an_agent_no_pane_shows_is_asleep_or_detached() {
    let remote = |pane, asleep| Agent {
        source: Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane,
            asleep,
        },
        ..agent(1, None)
    };
    let last = |a: Agent| row(&rows(vec![a]), 1).meta.last().cloned();
    assert_eq!(last(remote(None, true)), Some(Meta::Text("Asleep".into())));
    assert_eq!(last(remote(None, false)), Some(Meta::Text("Detached".into())));
    assert_eq!(last(remote(Some(3), false)), Some(Meta::Text("claude".into())));
}

#[test]
fn a_pipelines_step_bar_counts_what_is_in() {
    let r = rows(vec![
        run("1 building"),
        stage(2, "plan", Status::Idle),
        stage(3, "build", Status::Done),
        stage(4, "build", Status::Working),
        stage(5, "merge", Status::Working),
    ]);
    let steps = &row(&r, 1).steps;
    let got: Vec<_> = steps.iter().map(|s| (s.name.as_str(), s.stages.len(), s.finished, s.done, s.current)).collect();
    assert_eq!(got, [("Plan", 1, 1, true, false), ("Build", 2, 1, false, true), ("Merge", 1, 0, false, false)]);
    assert_eq!(steps[1].stages, [Badge::Done, Badge::Working]);
    assert!(row(&r, 3).steps.is_empty(), "only the pipeline's row");
    // In review counts as in; every step done: no current one.
    let early = std::time::Instant::now();
    let r = rows(vec![run("1 in review"), stage(2, "plan", Status::Idle), Agent { finished: early, ..stage(3, "build", Status::Done) }]);
    let steps = &row(&r, 1).steps;
    assert_eq!(steps[0].stages, [Badge::InReview]);
    assert!(steps.iter().all(|s| s.done && !s.current));
    assert!(row(&rows(vec![run("")]), 1).steps.is_empty());
}

/// An agent that started a run is listed once, in Pipelines, with its run nested under it
/// (agent, run, its stage), its other helpers under it as ever; no link chips. A run from a
/// shell is a top-level card in Pipelines.
#[test]
fn an_agent_with_a_pipeline_is_listed_once_in_pipelines_with_the_run_nested_under_it() {
    let mut run = pipeline(2, Status::Working);
    run.team = Team { parent: Some(key(1)), started: 10, ..run.team };
    let mut stage = agent(5, None);
    stage.team.parent = Some(key(2));
    let shell = pipeline(3, Status::Working);
    let r = rows(vec![agent(1, None), run, stage, shell, helper(4, "h", None, 4), agent(9, None)]);
    let lead = r.find(key(1)).unwrap();
    assert_eq!(r.rows.iter().filter(|x| x.key() == key(1)).count(), 1, "once");
    let (section, teams) = &r.sections[0];
    assert_eq!(*section, Section::Pipelines);
    let tops: Vec<AgentKey> = r.teams[teams.clone()].iter().map(|t| t.key).collect();
    assert!(tops.contains(&key(1)) && tops.contains(&key(3)), "{tops:?}");
    let team: Vec<AgentKey> = r.rows[r.team_of(lead).rows.clone()].iter().map(|x| x.key()).collect();
    assert_eq!(team[0], key(1));
    for k in [2, 5, 4] {
        assert!(team.contains(&key(k)), "{k} under the agent: {team:?}");
    }
    let run_row = &r.rows[r.find(key(2)).unwrap()];
    let stage_row = &r.rows[r.find(key(5)).unwrap()];
    assert_eq!(stage_row.parent, r.find(key(2)), "the stage hangs off the run");
    assert!(run_row.parent == Some(lead));
    // The shell's run leads its own team; the other agent is by its status, after.
    assert_eq!(r.rows[r.find(key(3)).unwrap()].parent, None);
    assert!(r.sections[1..].iter().any(|(_, t)| r.teams[t.clone()].iter().any(|t| t.key == key(9))));
}

#[test]
fn the_header_counts_agents_by_their_own_status() {
    let with = |status| Agent { status, ..agent(0, None) };
    let list = |statuses: &[Status]| -> Vec<Agent> {
        statuses.iter().enumerate().map(|(i, s)| Agent { pane: key(10 + i as u64), name: format!("n{i}"), ..with(*s) }).collect()
    };
    let words = |a: Vec<Agent>| rows(a).counts.into_iter().map(|(_, t)| t).collect::<Vec<_>>();
    assert_eq!(words(list(&[Status::NeedsYou])), ["1 needs you"]);
    assert_eq!(words(list(&[Status::Working, Status::NeedsYou, Status::NeedsYou, Status::Idle, Status::Done])), ["2 need you", "1 working"]);
    assert!(words(list(&[Status::Idle, Status::Done])).is_empty(), "zeros left out");
    assert_eq!(rows(list(&[Status::NeedsYou])).counts[0].0, Badge::NeedsYou);
    // Pipelines aren't counted; a stage in review is.
    let mut agents = vec![run("1 in review"), stage(2, "build", Status::Idle), stage(3, "build", Status::Working)];
    assert_eq!(words(agents.clone()), ["1 working", "1 in review"]);
    agents[0].status = Status::NeedsYou;
    assert_eq!(words(agents), ["1 working", "1 in review"]);
    // A lead's own status, not its team's: the idle lead of a team with a helper that needs you.
    let team = vec![agent(1, None), Agent { status: Status::NeedsYou, ..agent(2, Some(1)) }];
    let r = rows(team);
    assert_eq!(row(&r, 1).badge, Badge::NeedsYou);
    assert_eq!(r.counts, [(Badge::NeedsYou, "1 needs you".to_string())]);
}

#[test]
fn breathing_find_and_index() {
    let r = rows(vec![agent(1, None), agent(2, None)]);
    assert!(!r.breathes);
    assert_eq!((r.find(key(2)), r.find(key(9))), (Some(1), None));
    let r = rows(vec![agent(1, None), Agent { status: Status::Working, ..agent(2, Some(1)) }]);
    assert!(r.breathes, "a working member's badge breathes");
    assert_eq!(r.index.len(), 2);
    assert_eq!(r.team_of(1).key, key(1));
}

/// A stage that finished unseen (Done) makes the team's status Done, but the pipeline's own
/// badge says its run is still at work; one needing you wins over that.
#[test]
fn a_pipelines_badge_is_its_run_not_an_unseen_finished_stage() {
    let r = rows(vec![run("2 building"), stage(2, "plan", Status::Done), stage(3, "build", Status::Working)]);
    assert_eq!(row(&r, 1).badge, Badge::Working);
    let r = rows(vec![run("2 building"), stage(2, "plan", Status::Done), stage(3, "build", Status::Working), stage(4, "build", Status::NeedsYou)]);
    assert_eq!(row(&r, 1).badge, Badge::NeedsYou);
    let r = rows(vec![run(""), stage(2, "plan", Status::Done)]);
    assert_eq!(row(&r, 1).badge, Badge::Done, "nothing at work: as the team stands");
}

/// A stage on an ssh host with no pane on it (most of them) doesn't say Detached.
#[test]
fn a_member_no_pane_shows_says_nothing_of_it() {
    let mut s = stage(2, "build", Status::Working);
    s.source = Source::Remote {
        host: "devbox".into(),
        target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
        session: "s".into(),
        pane: None,
        asleep: false,
    };
    let r = rows(vec![run("1 building"), s]);
    assert!(!row(&r, 2).meta.iter().any(|m| matches!(m, Meta::Text(t) if t == "Detached" || t == "Asleep")), "{:?}", row(&r, 2).meta);
}

/// A run that says `1 in review` with three idle stages (a plan done long ago, a builder
/// merged, one whose work waits): only the one idle the shortest while is in review, and the
/// header says what the run says.
#[test]
fn only_as_many_stages_as_the_run_says_are_in_review() {
    let then = std::time::Instant::now();
    let idle_at = |pane, role: &str, secs| Agent { finished: then + std::time::Duration::from_secs(secs), ..stage(pane, role, Status::Idle) };
    let agents = vec![
        run("1 building · 1 in review"),
        idle_at(2, "plan", 0),
        idle_at(3, "build", 10),
        idle_at(4, "build", 20),
        stage(5, "build", Status::Working),
    ];
    let r = rows(agents);
    let purple: Vec<u64> = badges(&r).into_iter().filter(|(_, b)| *b == Badge::InReview).map(|(n, _)| n).collect();
    assert_eq!(purple, [4]);
    assert_eq!(r.counts.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>(), ["1 working", "1 in review"]);
    // Two in review: the two latest.
    let agents = vec![run("2 in review"), idle_at(2, "plan", 0), idle_at(3, "build", 10), idle_at(4, "build", 20)];
    let mut purple: Vec<u64> = badges(&rows(agents)).into_iter().filter(|(_, b)| *b == Badge::InReview).map(|(n, _)| n).collect();
    purple.sort();
    assert_eq!(purple, [3, 4]);
}

/// A stage that finished unseen is Done, and so is one no pane shows (it's never seen): the
/// one really in review can be Done, and it's purple all the same.
#[test]
fn a_stage_in_review_can_be_one_that_finished_unseen() {
    let then = std::time::Instant::now();
    let at = |pane, role: &str, status, secs| Agent { finished: then + std::time::Duration::from_secs(secs), ..stage(pane, role, status) };
    let agents =
        vec![run("1 building · 1 in review"), at(2, "plan", Status::Idle, 0), at(3, "build", Status::Done, 20), stage(4, "build", Status::Working)];
    let r = rows(agents);
    assert_eq!(row(&r, 3).badge, Badge::InReview);
    assert_eq!(row(&r, 2).badge, Badge::Idle, "the plan finished long before");
    let steps = &row(&r, 1).steps;
    assert_eq!(steps[1].stages.iter().filter(|b| **b == Badge::InReview).count(), 1);
}

/// While an agent's title says a task, its name is that task: its row's first line, and the
/// pipelines it started, call it by its session, else its folder, else its kind, so the task
/// isn't said twice.
#[test]
fn a_task_is_not_said_twice() {
    let busy = |session: Option<&str>, cwd: Option<&str>| Agent {
        name: "Fix the login bug".into(),
        task: Some("Fix the login bug".into()),
        session: session.map(Into::into),
        cwd: cwd.map(PathBuf::from),
        ..agent(1, None)
    };
    let first = |a: Agent| row(&rows(vec![a]), 1).name.clone();
    assert_eq!(first(busy(Some("build-2"), Some("/home/u/code/nex"))), "build-2");
    assert_eq!(first(busy(None, Some("/home/u/code/nex"))), "nex");
    assert_eq!(first(busy(None, None)), "claude");
    assert_eq!(row(&rows(vec![busy(None, Some("/home/u/code/nex"))]), 1).task.as_deref(), Some("Fix the login bug"));
    // Without a task, its name first, and nothing on line 2.
    let idle = Agent { task: None, ..busy(None, Some("/home/u/code/nex")) };
    assert_eq!(first(idle.clone()), "Fix the login bug");
    assert_eq!(row(&rows(vec![idle]), 1).task, None);
    // A task that's its title again (a session named after its title: `✳ Job Search`) isn't
    // said twice, on a card or a member's row; a title cut short gives way to its whole task.
    let same = Agent { name: "Job Search".into(), session: Some("Job Search".into()), task: Some("Job Search".into()), ..agent(1, None) };
    assert_eq!((row(&rows(vec![same.clone()]), 1).name.as_str(), row(&rows(vec![same]), 1).task.as_deref()), ("Job Search", None));
    let cut = Agent {
        name: "Agents pane redesign to Round".into(),
        session: Some("Agents pane redesign to Round".into()),
        task: Some("Agents pane redesign to Round 7".into()),
        ..agent(1, None)
    };
    let r = rows(vec![cut]);
    assert_eq!((row(&r, 1).name.as_str(), row(&r, 1).task.as_deref()), ("Agents pane redesign to Round 7", None));
    let mut part = Agent {
        name: "Part-3.md build task".into(),
        session: Some("Part-3.md build task".into()),
        task: Some("Part-3.md build task".into()),
        ..agent(2, None)
    };
    part.team.parent = Some(key(1));
    let r = rows(vec![agent(1, None), part]);
    assert_eq!((row(&r, 2).name.as_str(), row(&r, 2).task.as_deref()), ("Part-3.md build task", None));

    // A member with no session: its kind, not its task.
    let mut helper = busy(None, None);
    helper.pane = key(2);
    helper.team.parent = Some(key(1));
    let r = rows(vec![agent(1, None), helper]);
    assert_eq!(row(&r, 2).name, "claude");
}

/// The header counts an agent working with its sub-agents once, as the tab badge does.
#[test]
fn the_header_doesnt_count_sub_agents() {
    let lead = Agent { status: Status::Working, ..agent(1, None) };
    let subs = (2..5).map(|p| Agent { status: Status::Working, ..sub(p, Some("Explore"), p) });
    let r = rows(std::iter::once(lead).chain(subs).collect());
    assert_eq!(r.counts, [(Badge::Working, "1 working".to_string())]);
}

/// Looking at an old stage's pane (Done turning Idle) doesn't make it the latest to finish:
/// the stage really in review keeps the purple.
#[test]
fn looking_at_an_old_stage_doesnt_move_the_review() {
    let then = std::time::Instant::now();
    let secs = |s| then + std::time::Duration::from_secs(s);
    // The plan finished first but was looked at just now; the builder finished later, unseen.
    let plan = Agent { since: secs(100), finished: secs(0), ..stage(2, "plan", Status::Idle) };
    let build = Agent { since: secs(20), finished: secs(20), ..stage(3, "build", Status::Done) };
    let r = rows(vec![run("1 in review"), plan, build]);
    assert_eq!((row(&r, 2).badge, row(&r, 3).badge), (Badge::Idle, Badge::InReview));
}

/// A sleeping agent's card says its name on its middle line, as an awake one's says its
/// task there: its title is gone, so without this the line was empty.
#[test]
fn a_sleeping_agents_card_shows_its_name() {
    let asleep = Agent {
        name: "Job Search".into(),
        task: None,
        session: Some("Job Search".into()),
        cwd: Some(PathBuf::from("/home/u/code/self-mastery")),
        source: Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane: None,
            asleep: true,
        },
        ..agent(1, None)
    };
    let r = rows(vec![asleep]);
    assert_eq!(row(&r, 1).name, "Job Search", "its name on line 1, as an awake one's");
    assert_eq!(row(&r, 1).task, None, "and not again on line 2");
    // Awake with a task: its session on the first line, its task in the middle.
    let awake = Agent { task: Some("Fix the login bug".into()), name: "Fix the login bug".into(), session: Some("build".into()), ..agent(2, None) };
    let r = rows(vec![awake]);
    assert_eq!((row(&r, 2).name.as_str(), row(&r, 2).task.as_deref()), ("build", Some("Fix the login bug")));
}

/// The top rows' keys, as listed.
fn tops(r: &Rows) -> Vec<u64> {
    r.teams.iter().map(|t| num(t.key)).collect()
}

/// A card's place goes by the name on it (its session's, while its title says a task). Asleep
/// and detached agents are in among the others.
#[test]
fn cards_are_sorted_by_the_name_they_show() {
    let remote = |pane: u64, name: &str, asleep| Agent {
        name: name.into(),
        source: Source::Remote {
            host: "devbox".into(),
            target: crate::remote::SshTarget { opts: vec![], destination: "devbox".into() },
            session: "s".into(),
            pane: None,
            asleep,
        },
        ..agent(pane, None)
    };
    let tasked = Agent { name: "Aim higher".into(), task: Some("Aim higher".into()), session: Some("yak".into()), ..agent(1, None) };
    let cat = Agent { name: "cat".into(), tab: Some(0), ..agent(4, None) };
    let r = rows(vec![tasked, remote(2, "Bee", true), remote(3, "deer", false), cat]);
    assert_eq!(tops(&r), [2, 4, 3, 1]);
    let names: Vec<&str> = r.teams.iter().map(|t| r.rows[t.rows.start].name.as_str()).collect();
    assert_eq!(names, ["Bee", "cat", "deer", "yak"]);
}

#[test]
fn a_rename_moves_a_card_and_a_tab_change_doesnt() {
    let named = |pane, name: &str, tab| Agent { name: name.into(), tab: Some(tab), ..agent(pane, None) };
    assert_eq!(tops(&rows(vec![named(1, "ant", 0), named(2, "bee", 1), named(3, "cat", 2)])), [1, 2, 3]);
    assert_eq!(tops(&rows(vec![named(3, "cat", 0), named(2, "bee", 1), named(1, "ant", 2)])), [1, 2, 3], "tabs swapped");
    assert_eq!(tops(&rows(vec![named(1, "dog", 0), named(2, "bee", 1), named(3, "cat", 2)])), [2, 3, 1], "ant renamed");
}

#[test]
fn pipelines_and_helpers_dont_go_by_name() {
    let named = |name: &str, a: Agent| Agent { name: name.into(), ..a };
    // Each started at its key.
    let r = rows(vec![
        named("alpha", pipeline(1, Status::Working)),
        named("zeta", pipeline(2, Status::Working)),
        agent(3, None),
        named("zoo", agent(4, Some(3))),
        named("ape", agent(5, Some(3))),
    ]);
    assert_eq!(tops(&r), [2, 1, 3], "newest run first");
    let members = r.team_of(r.find(key(3)).unwrap()).members();
    let members: Vec<u64> = r.rows[members].iter().map(|r| num(r.key())).collect();
    assert_eq!(members, [4, 5], "in the order they started");
}

/// A finished run's line 2 reads as words, not its runner's raw summary, and its badge says
/// how it ended: a red cross with work not approved, a check with it all merged.
#[test]
fn a_finished_run_says_how_it_ended_in_words() {
    for (title, words, badge) in [
        (
            "1 failed \u{2014} \u{2717} finished. merge approved 0: nothing; not approved: build",
            "Finished \u{00b7} build not approved",
            Badge::Failed,
        ),
        ("1 merged \u{2014} \u{2713} finished. merge approved 1: build (PR 27)", "Finished \u{00b7} build (PR 27) merged", Badge::Done),
        (
            "2 merged \u{00b7} 1 failed \u{2014} \u{2717} finished. merge approved 2: build (PR 7), build-2 (PR 8); not approved: build-3",
            "Finished \u{00b7} build (PR 7), build-2 (PR 8) merged \u{00b7} build-3 not approved",
            Badge::Failed,
        ),
        // Stopped part way: failed too, in its own words.
        ("stage 2 of 3: build \u{2014} \u{2717} stopped: build failed", "\u{2717} stopped: build failed", Badge::Failed),
    ] {
        let r = rows(vec![Agent { status: Status::Idle, ..run(title) }]);
        assert_eq!(row(&r, 1).task.as_deref(), Some(words), "{title}");
        assert_eq!(row(&r, 1).badge, badge, "{title}");
    }
    // Still running: as it was.
    let r = rows(vec![run("2 building \u{2014} build-2 finished")]);
    assert_eq!((row(&r, 1).task.as_deref(), row(&r, 1).badge), (Some("build-2 finished"), Badge::Working));
}
