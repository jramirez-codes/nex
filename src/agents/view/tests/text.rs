//! The rows' words.

use std::path::PathBuf;

use super::*;
use crate::agents::view::paint::text::{capitalized, counts, folder, in_review, session_name, task, worktree};

fn at(path: &str) -> Agent {
    Agent { cwd: Some(PathBuf::from(path)), ..agent(1, None) }
}

#[test]
fn capitalizing_and_session_names() {
    assert_eq!((capitalized("build").as_str(), capitalized("").as_str(), capitalized("élan").as_str()), ("Build", "", "Élan"));
    let a = Agent { session: Some("build-2".into()), ..agent(1, None) };
    assert_eq!(session_name(&a), "build-2");
    assert_eq!(session_name(&Agent { session: Some(String::new()), ..a.clone() }), "a1", "its name when the session has none");
    assert_eq!(session_name(&Agent { session: None, ..a }), "a1");
}

#[test]
fn a_folder_is_the_last_part_of_the_cwd() {
    assert_eq!(folder(&at("/home/u/code/nex")), Some("nex".into()));
    assert_eq!(folder(&at("/")), Some("/".into()));
    assert_eq!(folder(&agent(1, None)), None);
}

#[test]
fn a_worktrees_short_name_drops_its_number_and_what_the_session_or_role_ends_it_with() {
    let short = |a: &Agent| worktree(a).map(|(s, _)| s);
    let path = "/home/u/.nex/worktrees/todo-demo-stats-1797688102";
    let session = |s: &str| Agent { session: Some(s.into()), ..at(path) };
    assert_eq!(short(&session("stats")), Some("stats".into()));
    assert_eq!(short(&session("stats-2")), Some("stats".into()), "the session's number doesn't count");
    assert_eq!(short(&session("other")), Some("todo-demo-stats".into()), "else the whole thing");
    assert_eq!(short(&session("todo")), Some("todo-demo-stats".into()), "only at the end, after a dash");
    let mut roled = at(path);
    roled.team.role = Some(" demo-stats ".into());
    assert_eq!(short(&roled), Some("demo-stats".into()));
    assert_eq!(short(&at("/home/u/.nex/worktrees/tab-restore-17")), Some("tab-restore".into()));
    assert_eq!(short(&at("/home/u/.nex/worktrees/plain")), Some("plain".into()), "no number to drop");
    assert_eq!(worktree(&at(path)).unwrap().1, path);
    assert_eq!(worktree(&at("/home/u/code/nex")), None);
    assert_eq!(worktree(&at("/worktrees")), None, "not inside one");
    assert_eq!(worktree(&agent(1, None)), None);
}

#[test]
fn tasks_and_how_a_run_stands() {
    let title = nex_host::proto::pipeline_title("2 building \u{00b7} 1 in review", "build-2 finished");
    let p = Agent { task: Some(title), ..pipeline(1, Status::Working) };
    assert_eq!((task(&p), counts(&p)), (Some("build-2 finished".into()), "2 building \u{00b7} 1 in review"));
    assert_eq!(counts(&pipeline(1, Status::Idle)), "");
    assert_eq!(task(&Agent { task: Some(" fix it ".into()), ..agent(1, None) }), Some("fix it".into()));
}

#[test]
fn how_many_a_run_says_are_in_review() {
    let run = |title: &str| Agent { task: Some(title.into()), ..agent(1, None) };
    assert_eq!(in_review(&run("2 building · 3 in review — build-2 finished")), 3);
    assert_eq!(in_review(&run("1 in review")), 1);
    assert_eq!(in_review(&run("2 building")), 0);
    assert_eq!(in_review(&Agent { task: None, ..agent(1, None) }), 0);
}
