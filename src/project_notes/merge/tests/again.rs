//! The second round of the review: short lines, changes that touch, blanks at the end.

use super::{began_from, check, lines, merged};
use crate::project_notes::merge::{Clash, merge, merge_texts, place};

#[test]
fn a_task_put_in_for_another_is_not_that_one_edited() {
    check(&[
        ("- [ ] buy milk", "- [x] buy milk", "- [ ] buy eggs", "- [x] buy milk\n- [ ] buy eggs"),
        ("- [ ] buy milk", "- [ ] buy eggs", "- [x] buy milk", "- [ ] buy eggs\n- [x] buy milk"),
        ("- call Bob", "- call Bob about the invoice", "- call Ann", "- call Bob about the invoice\n- call Ann"),
        ("- [ ] buy milk for Ann", "- [x] buy milk for Ann", "- [ ] buy eggs for Bob", "- [x] buy milk for Ann\n- [ ] buy eggs for Bob"),
        ("- [ ] item1", "- [x] item1", "- [ ] item2", "- [x] item1\n- [ ] item2"),
        // The same task still, with more to it.
        ("- [ ] milk", "- [x] milk", "- [ ] oat milk", "- [x] oat milk"),
        // I was in the middle of a word when it was saved.
        ("- [ ] buy mil", "- [ ] buy milk", "- [x] buy mil", "- [x] buy milk"),
        ("- [ ] mil", "- [ ] milk", "- [x] mil", "- [x] milk"),
        ("- [ ] milk", "- [x] milk", "- [ ] silk", "- [x] milk\n- [ ] silk"),
        ("- [ ] room 1", "- [x] room 1", "- [ ] room 12", "- [x] room 1\n- [ ] room 12"),
    ]);
}

#[test]
fn a_blank_just_typed_stays_at_the_end() {
    check(&[
        ("buy milk", "buy milk ", "buy oat milk", "buy oat milk "),
        ("buy milk ", "buy milk", "buy oat milk ", "buy oat milk"),
        ("buy milk", "buy milk", "buy oat milk ", "buy oat milk "),
        ("buy milk", "buy milk ", "buy oat milk  ", "buy oat milk  "),
    ]);
    for theirs in ["buy oat milk", "buy milk today"] {
        let out = merged("buy milk", "buy milk ", theirs, Clash::Both);
        assert_eq!(place(&lines("buy milk "), &out, 0, 9), (0, theirs.len() + 1), "{theirs:?}");
    }
}

#[test]
fn changes_that_touch_keep_both_lines() {
    let all = [
        ("at 4:30", "at 5:30", "at 4:45"),
        ("http://x.com/a", "http://x.com/b", "http://y.com/a"),
        ("\u{4f1a}\u{8b70}\u{306f}\u{6708}\u{66dc}", "\u{4f1a}\u{8b70}\u{306f}\u{706b}\u{66dc}", "\u{4f1a}\u{8b70}\u{306f}\u{6708}\u{672b}"),
        ("3\u{6708}4\u{65e5}", "5\u{6708}4\u{65e5}", "3\u{6708}6\u{65e5}"),
        ("use v1.2 here", "use v1.2.3 here", "use v1.4 here"),
        ("at 4:30", "at 4", "at 5:30"),
    ];
    for (base, mine, theirs) in all {
        check(&[(base, mine, theirs, &format!("{mine}\n{theirs}")), (base, theirs, mine, &format!("{theirs}\n{mine}"))]);
        // Undoing over a save: theirs is right.
        assert_eq!(super::text(&merged(base, mine, theirs, Clash::Theirs)), theirs);
    }
    check(&[
        ("at 4:30 in town", "at 5:30 in town", "at 4:30 in Rome", "at 5:30 in Rome"),
        // The blank after a list mark stays, though theirs took out the indent it was.
        (" at 5:30", "- at 5:30 now", "at 5:30", "- at 5:30 now"),
        // Both made one of the changes.
        ("be there at 4:30", "be there at 5:30", "be there at 5:45", "be there at 5:45"),
        ("a foo, b", "a **foo**, b", "a food, b", "a **food**, b"),
        // Far apart in a sentence without blanks.
        (
            "\u{4eca}\u{65e5}\u{306f}\u{6674}\u{308c}",
            "\u{660e}\u{65e5}\u{306f}\u{6674}\u{308c}",
            "\u{4eca}\u{65e5}\u{306f}\u{6674}\u{5929}",
            "\u{660e}\u{65e5}\u{306f}\u{6674}\u{5929}",
        ),
    ]);
}

#[test]
fn a_word_taken_out_by_a_save_is_gone_from_what_was_made_of_it() {
    let after = |base: &str, tried: &str, theirs: &str| {
        let all = [tried.to_string()];
        merge_texts(began_from(base, &all, theirs), tried, theirs)
    };
    assert_eq!(after("a b c", "a c", "a b c d"), "a c d");
    assert_eq!(after("due Friday", "due Monday", "due Friday, not Monday"), "due Monday\ndue Friday, not Monday");
    // It landed, and theirs went on from it.
    let tried = ["a c".to_string()];
    assert_eq!(began_from("a b c", &tried, "a c d"), "a c");
}

#[test]
fn a_line_both_add_is_there_once_beside_a_line_that_changed() {
    check(&[
        ("a\nold\n", "a\nX\n", "a\nX\nold\n", "a\nX\n"),
        ("a\nold\n", "a\nX\nold\n", "a\nX\n", "a\nX\n"),
        ("- buy milk", "- X\n- m", "- buy oat milk\n- X\n- t", "- buy oat milk\n- X\n- m\n- t"),
        ("a\nold\ngone", "a\nX\nY", "a\nX\nold\nY\ngone", "a\nX\nY"),
        // A code block goes as one.
        ("a\nold", "a\n```sh\nm\n```", "a\n```sh\nt\n```\nold", "a\n```sh\nt\n```\n```sh\nm\n```"),
    ]);
}

/// Mine ticks, theirs puts other tasks in place of some, often with a word in common: a tick
/// stays on its task, and no line is of two.
#[test]
fn a_tick_stays_on_its_own_task() {
    const VERBS: [&str; 4] = ["buy", "call", "fix", "send"];
    const THINGS: [&str; 6] = ["milk", "eggs", "Ann", "Bob", "door", "note"];
    for seed in 0..5000 {
        let mut rng = super::random::Rng::new(seed);
        let mut tasks: Vec<String> = VERBS.iter().flat_map(|v| THINGS.iter().map(move |t| format!("{v} {t}"))).collect();
        let mut take = |rng: &mut super::random::Rng| tasks.swap_remove(rng.below(tasks.len()));
        let base: Vec<String> = (0..1 + rng.below(6)).map(|_| format!("- [ ] {}", take(&mut rng))).collect();
        let (mut mine, mut theirs) = (base.clone(), base.clone());
        for line in &mut mine {
            if rng.below(2) == 0 {
                *line = line.replacen("[ ]", "[x]", 1);
            }
        }
        for line in &mut theirs {
            if rng.below(2) == 0 {
                *line = format!("- [ ] {}", take(&mut rng));
            }
        }
        let ticked = |note: &[String]| note.iter().filter(|l| l.contains("[x]")).cloned().collect::<Vec<_>>();
        for (a, b) in [(&mine, &theirs), (&theirs, &mine)] {
            let out: Vec<String> = merge(&base, a, b, Clash::Both).into_iter().map(|l| l.text).collect();
            assert_eq!(ticked(&out), ticked(&mine), "seed {seed}: {base:?} {a:?} {b:?} {out:?}");
            let strange = out.iter().find(|l| !mine.contains(l) && !theirs.contains(l));
            assert_eq!(strange, None, "seed {seed}: {base:?} {a:?} {b:?}");
            let new = theirs.iter().filter(|l| !base.contains(l));
            assert!(new.clone().all(|l| out.contains(l)), "seed {seed}: {base:?} {a:?} {b:?} {out:?}");
        }
    }
}
