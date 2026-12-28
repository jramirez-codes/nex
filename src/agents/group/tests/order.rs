//! The order of the cards inside a section: by the agent's type, then by name.

use super::*;
use crate::agents::group::order::name_key;

fn named(pane: u64, kind: AgentKind, name: &str) -> Agent {
    Agent { kind, name: name.into(), ..agent(pane, Status::Idle, None, 0) }
}

/// `names` in the order their cards come, all of them Claude Code's.
fn sorted<'a>(names: &[&'a str]) -> Vec<&'a str> {
    let agents: Vec<Agent> = names.iter().enumerate().map(|(i, n)| named(i as u64 + 1, AgentKind::CLAUDE, n)).collect();
    idle(&agents).into_iter().map(|k| names[k as usize - 1]).collect()
}

/// The keys of the first section's cards.
fn idle(agents: &[Agent]) -> Vec<u64> {
    board(agents).sections[0].1.iter().map(|g| num(g.key())).collect()
}

#[test]
fn types_come_first_then_names() {
    let [pi, opencode] = ["pi", "opencode"].map(|k| AgentKind::from_name(k).unwrap());
    let agents = [
        named(6, opencode, "omega"),
        named(1, pi, "alpha"),
        named(2, AgentKind::CODEX, "beta"),
        named(3, AgentKind::CLAUDE, "zeta"),
        named(4, AgentKind::CODEX, "alpha"),
        named(5, AgentKind::CLAUDE, "gamma"),
    ];
    assert_eq!(idle(&agents), [5, 3, 4, 2, 6, 1]);
}

#[test]
fn case_and_leading_symbols_dont_matter_and_numbers_count_as_numbers() {
    assert_eq!(sorted(&["Zoo", "apple", "Banana"]), ["apple", "Banana", "Zoo"]);
    assert_eq!(sorted(&["gum", "($) Foo", "\u{2733} egg"]), ["\u{2733} egg", "($) Foo", "gum"]);
    assert_eq!(sorted(&["build-10", "build-2", "build", "build-1"]), ["build", "build-1", "build-2", "build-10"]);
    assert_eq!(sorted(&["v1.10", "v1.9", "20 fix", "#3 fix"]), ["#3 fix", "20 fix", "v1.9", "v1.10"]);
    // Longer than any integer type, and zeros in front.
    let long = "9".repeat(60);
    let longer = format!("1{}", "0".repeat(60));
    assert_eq!(sorted(&[&longer, &long, "0007"]), ["0007", &long, &longer]);
}

#[test]
fn names_with_no_letters_come_first_and_letters_outside_ascii_after_z() {
    assert_eq!(sorted(&["a", "***", "", "1"]), ["***", "", "1", "a"], "nothing to go by: by key");
    let names = ["\u{65e5}\u{672c}", "\u{e9}clat", "\u{c9}clair", "zebra"];
    assert_eq!(sorted(&names), ["zebra", "\u{c9}clair", "\u{e9}clat", "\u{65e5}\u{672c}"]);
}

/// Names that compare the same go by their cards' keys, whichever way they are listed.
#[test]
fn equal_names_go_by_key() {
    let two = [named(1, AgentKind::CLAUDE, "Foo"), named(2, AgentKind::CLAUDE, "($) foo")];
    let back = [two[1].clone(), two[0].clone()];
    assert_eq!(idle(&two), [1, 2]);
    assert_eq!(idle(&back), [1, 2]);
}

/// Random agents, some of them helpers and pipelines: however they are shuffled and whatever
/// their tabs, the board lists them the same, each section sorted.
#[test]
fn the_order_doesnt_depend_on_the_order_the_agents_come_in() {
    let names = ["", "--", "Foo", "foo", "($) Foo", "foo 2", "foo 10", "foo 02", "\u{e9}a", "\u{130}x", "7", "bar"];
    let kinds = [AgentKind::CLAUDE, AgentKind::CODEX, AgentKind::from_name("pi").unwrap(), AgentKind::Pipeline];
    for seed in 1..=200u64 {
        let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut agents = Vec::new();
        for pane in 1..=20u64 {
            // A helper's lead is an agent before it, so there are no loops.
            let parent = if pane > 1 && below(4) == 0 { Some(1 + below(pane as usize - 1) as u64) } else { None };
            agents.push(Agent {
                kind: kinds[below(kinds.len())],
                name: names[below(names.len())].into(),
                tab: Some(below(5)),
                ..agent(pane, Status::ALL[below(4)], parent, below(6) as u64)
            });
        }
        let listed = |agents: &[Agent]| {
            let b = board(agents);
            let sections: Vec<(Status, Shape)> = b.sections.iter().map(|(s, g)| (*s, shape(g))).collect();
            (shape(&b.pipelines), sections)
        };
        let first = listed(&agents);
        for _ in 0..5 {
            for i in (1..agents.len()).rev() {
                agents.swap(i, below(i + 1));
            }
            agents[0].tab = Some(below(9));
            assert_eq!(listed(&agents), first, "seed {seed}");
        }
        for (_, teams) in board(&agents).sections {
            let keys: Vec<_> = teams.iter().map(|g| (g.lead.kind.process(), name_key(&g.lead.name), g.key())).collect();
            assert!(keys.is_sorted(), "seed {seed}: {keys:?}");
        }
    }
}
