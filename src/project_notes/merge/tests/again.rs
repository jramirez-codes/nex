//! From the review: short lines, changes that touch, blanks at the end, ticks among tasks alike.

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

/// `n` tasks alike but for a number, with `line` making each line of its number.
fn servers(n: usize, line: impl Fn(usize) -> String) -> String {
    (1..=n).map(line).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_tick_stays_on_its_task_among_tasks_alike() {
    check(&[
        (
            "- [ ] water the plants\n- [ ] water the garden",
            "- [ ] water the plants\n- [x] water the garden",
            "- [ ] water the garden (Mon)\n- [ ] water the lawn (Tue)",
            "- [x] water the garden (Mon)\n- [ ] water the lawn (Tue)",
        ),
        (
            "- [ ] check server 1\n- [ ] check server 2",
            "- [ ] check server 1\n- [x] check server 2",
            "  - [ ] check server 2\n  - [ ] check server 3",
            "  - [x] check server 2\n  - [ ] check server 3",
        ),
        // The task itself went further down: it isn't the one now in its place.
        (
            "- [ ] check server 1\n- [ ] eggs",
            "- [x] check server 1\n- [ ] eggs",
            "- [ ] check server 4\n- [ ] eggs\n  - [ ] check server 1",
            "- [x] check server 1\n- [ ] check server 4\n- [ ] eggs\n  - [ ] check server 1",
        ),
    ]);
    // More lines than are compared pair by pair.
    let base = servers(101, |n| format!("- [ ] check server {n}"));
    let mine = servers(101, |n| format!("- [{}] check server {n}", if n == 50 { "x" } else { " " }));
    let theirs = servers(101, |n| format!("  - [ ] check server {n}"));
    check(&[(
        &base,
        &mine,
        &format!("# Servers\n{theirs}"),
        &format!("# Servers\n{}", theirs.replace("[ ] check server 50", "[x] check server 50")),
    )]);
}

#[test]
fn a_replacement_theirs_has_in_part_stays_in_order() {
    check(&[("a b c\nq r s", "X\nY", "a b c d\nX\nq r s", "a b c d\nX\nY")]);
}

#[test]
fn blanks_alone_tell_whether_a_save_landed() {
    for (base, tried, theirs, want) in [
        ("- x y", "  - x y", "- x y z", "  - x y z"),
        ("buy milk", "buy milk ", "buy oat milk", "buy oat milk "),
        ("- x y", "  - x y", "  - x y z", "  - x y z"),
    ] {
        let all = [tried.to_string()];
        assert_eq!(merge_texts(began_from(base, &all, theirs), tried, theirs), want, "{base:?} {theirs:?}");
    }
    let tried = ["  - x y".to_string()];
    assert_eq!(began_from("- x y", &tried, "  - x y z"), "  - x y");
}

#[test]
fn a_blank_the_other_side_typed_at_the_end_stays() {
    check(&[("buy milk", "buy oat milk", "buy milk ", "buy oat milk "), ("buy milk ", "buy oat milk ", "buy milk", "buy oat milk ")]);
}

#[test]
fn a_very_long_word_is_of_one_place() {
    let of = |a: &str, b: &str| format!("see x.{a}/{}{b} now", "p/".repeat(80));
    check(&[(&of("com", "a"), &of("com", "b"), &of("org", "a"), &format!("{}\n{}", of("com", "b"), of("org", "a")))]);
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

/// Theirs makes a task much longer and puts one like it before or after it: the tick stays on the
/// task that still has all of its words.
#[test]
fn a_tick_stays_on_a_task_made_much_longer() {
    check(&[(
        "- [ ] water the plants\n- [ ] water the garden",
        "- [ ] water the plants\n- [x] water the garden",
        "- [ ] water the garden (Mon) before the big party on Sunday\n- [ ] water the lawn (Tue)",
        "- [x] water the garden (Mon) before the big party on Sunday\n- [ ] water the lawn (Tue)",
    )]);
    let tasks = [
        ["water the plants", "water the garden", "water the lawn"],
        ["call Ann about milk", "call Bob about milk", "call Eve about milk"],
        ["send the note to Ann", "send the note to Bob", "send the note to Eve"],
    ];
    // Two to four times as long.
    let more = ["for the party", "before the big party on Sunday", "before the big party on Sunday with all of them"];
    for ([other, task, new], more) in tasks.into_iter().flat_map(|t| more.map(|m| (t, m))) {
        let long = format!("{task} {more}");
        for base in [format!("- [ ] {other}\n- [ ] {task}"), format!("- [ ] {task}\n- [ ] {other}"), format!("- [ ] {task}")] {
            let mine = base.replace(&format!("[ ] {task}"), &format!("[x] {task}"));
            for theirs in [format!("- [ ] {long}\n- [ ] {new} (Tue)"), format!("- [ ] {new}\n- [ ] {long}")] {
                let wanted = theirs.replace(&format!("[ ] {long}"), &format!("[x] {long}"));
                check(&[(&base, &mine, &theirs, &wanted)]);
            }
        }
    }
}

/// The agent rewords a task and adds a line made of the task's words, much shorter or longer than
/// it: my tick or words go to the task.
#[test]
fn a_line_made_of_a_tasks_words_is_not_that_task() {
    let long = "ask Eve whether Bob can call today about the";
    let cases = [
        (format!("{long} invoice"), format!("{long} bill"), "call Bob today".to_string()),
        ("call Bob today".to_string(), "call Bob tomorrow".to_string(), format!("{long} invoice")),
    ];
    for (task, reworded, new) in &cases {
        let base = format!("- [ ] {task}");
        for theirs in [format!("- [ ] {reworded}\n- [ ] {new}"), format!("- [ ] {new}\n- [ ] {reworded}")] {
            let ticked = theirs.replace(&format!("[ ] {reworded}"), &format!("[x] {reworded}"));
            check(&[(&base, &format!("- [x] {task}"), &theirs, &ticked)]);
            let added = theirs.replace(reworded, &format!("{reworded} (Ann)"));
            check(&[(&base, &format!("{base} (Ann)"), &theirs, &added)]);
        }
    }
}

/// A short task has all its words in a long one that was there too: the long one, reworded, is
/// still itself, whether the short one is taken out or reworded.
#[test]
fn a_reworded_long_task_is_not_the_short_one_beside_it() {
    let (short, long) = ("- [ ] fix the tests", "- [ ] fix the flaky tests in the notes merge before the release");
    let (tag, ticked) = (long.replace("release", "tag"), |line: &str| line.replace("[ ]", "[x]"));
    let docs = "- [ ] fix the docs";
    check(&[
        (&format!("{short}\n{long}"), &format!("{short}\n{}", ticked(long)), &tag, &ticked(&tag)),
        (&format!("{long}\n{short}"), &format!("{}\n{short}", ticked(long)), &tag, &ticked(&tag)),
        (&format!("{short}\n{long}"), &format!("{}\n{long}", ticked(short)), &tag, &format!("{}\n{tag}", ticked(short))),
        (&format!("{long}\n{short}"), &format!("{long}\n{}", ticked(short)), &tag, &format!("{tag}\n{}", ticked(short))),
        (&format!("{short}\n{long}"), &format!("{short}\n{}", ticked(long)), &format!("{docs}\n{tag}"), &format!("{docs}\n{}", ticked(&tag))),
        (&format!("{long}\n{short}"), &format!("{}\n{short}", ticked(long)), &format!("{tag}\n{docs}"), &format!("{}\n{docs}", ticked(&tag))),
    ]);
}

/// The same with several such pairs in any order, the short task kept, taken out or reworded: each
/// long one is there once, with its own tick, and a short one I ticked is still there, ticked.
#[test]
fn ticks_stay_on_reworded_long_tasks_beside_short_ones() {
    for seed in 0..2000 {
        let mut rng = super::random::Rng::new(seed);
        let (mut base, mut mine, mut theirs, mut ticked) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for n in 0..1 + rng.below(4) {
            let short = format!("- [ ] fix{n} the tests{n}");
            let long = format!("- [ ] fix{n} the flaky tests{n} in the notes{n} before the");
            let tick = |line: &str, tick: bool| if tick { line.replace("[ ]", "[x]") } else { line.to_string() };
            let (short_ticked, long_ticked) = (rng.below(2) == 0, rng.below(2) == 0);
            let (mut was, mut my) =
                ([short.clone(), format!("{long} release{n}")], [tick(&short, short_ticked), tick(&format!("{long} release{n}"), long_ticked)]);
            let reworded = format!("{long} tag{n}");
            let mut new = match rng.below(3) {
                0 => vec![short.clone(), reworded.clone()],
                1 => vec![reworded.clone()],
                _ => vec![format!("- [ ] fix{n} the docs{n}"), reworded.clone()],
            };
            let kept = new[0] == short;
            if rng.below(2) == 0 {
                was.reverse();
                my.reverse();
                new.reverse();
            }
            base.extend(was);
            mine.extend(my);
            theirs.extend(new.clone());
            ticked.push((tick(&reworded, long_ticked), (short_ticked && (kept || new.len() == 1)).then(|| tick(&short, true))));
        }
        for (a, b) in [(&mine, &theirs), (&theirs, &mine)] {
            let out: Vec<String> = merge(&base, a, b, Clash::Both).into_iter().map(|l| l.text).collect();
            let told = || format!("seed {seed}: {base:?} {a:?} {b:?} {out:?}");
            assert_eq!(out.iter().filter(|l| l.contains("flaky")).count(), ticked.len(), "{}", told());
            for (long, short) in &ticked {
                assert!(out.contains(long) && short.as_ref().is_none_or(|s| out.contains(s)), "{long:?} {short:?} {}", told());
            }
        }
    }
}

/// The same with several tasks, long and short, some of them reworded, and such lines put in
/// anywhere: each task keeps its tick, and no new line gets one.
#[test]
fn ticks_stay_on_reworded_tasks_among_lines_of_their_words() {
    for seed in 0..2000 {
        let mut rng = super::random::Rng::new(seed);
        let count = 1 + rng.below(5);
        let long: Vec<bool> = (0..count).map(|_| rng.below(2) == 0).collect();
        let task = |n: usize, last: &str| match long[n] {
            true => format!("ask eve{n} whether bob{n} can call{n} today{n} about the {last}{n}"),
            false => format!("call{n} bob{n} {last}{n}"),
        };
        let new = |n: usize| match long[n] {
            true => format!("- [ ] call{n} bob{n} today{n}"),
            false => format!("- [ ] ask eve whether bob{n} can come and call{n} about all of the today{n}"),
        };
        let ticked: Vec<bool> = (0..count).map(|_| rng.below(2) == 0).collect();
        let reworded: Vec<bool> = (0..count).map(|_| rng.below(3) > 0).collect();
        let line = |n: usize, tick: bool, last: &str| format!("- [{}] {}", if tick { "x" } else { " " }, task(n, last));
        let base: Vec<String> = (0..count).map(|n| line(n, false, "today")).collect();
        let mine: Vec<String> = (0..count).map(|n| line(n, ticked[n], "today")).collect();
        let theirs_as =
            |ticks: &[bool]| -> Vec<String> { (0..count).map(|n| line(n, ticks[n], if reworded[n] { "later" } else { "today" })).collect() };
        let (mut theirs, mut wanted) = (theirs_as(&vec![false; count]), theirs_as(&ticked));
        for n in (0..count).filter(|n| reworded[*n]) {
            let at = rng.below(theirs.len() + 1);
            theirs.insert(at, new(n));
            wanted.insert(at, new(n));
        }
        for (a, b) in [(&mine, &theirs), (&theirs, &mine)] {
            let out: Vec<String> = merge(&base, a, b, Clash::Both).into_iter().map(|l| l.text).collect();
            assert_eq!(out, wanted, "seed {seed}: {base:?} {a:?} {b:?}");
        }
    }
}

/// Tasks of three and four words that differ in one. Mine ticks some; theirs indents or extends
/// every line and takes tasks out, puts in others like them, or moves one. A tick is on its own
/// task wherever that is, and never on another the note had. (A task taken out while one alike
/// but for a word comes in its place can't be told from a task reworded.) From seed 2000 on theirs
/// makes the note's own tasks two to four times as long, and leaves the new ones short.
#[test]
fn a_tick_stays_on_its_own_task_among_many_alike() {
    for seed in 0..4000 {
        let mut rng = super::random::Rng::new(seed);
        let grows = seed >= 2000;
        let long = seed % 200 == 0 && !grows;
        let task = |n: usize| match n % 3 {
            0 => format!("check server {n}"),
            1 => format!("water the plant {n}"),
            _ => format!("call {n} about milk"),
        };
        let count = if long { 101 + rng.below(40) } else { 1 + rng.below(8) };
        let base: Vec<usize> = (0..count).collect();
        let ticked: Vec<usize> = base.iter().copied().filter(|_| rng.below(3) == 0).collect();
        let mut theirs = base.clone();
        for new in 0..rng.below(4) {
            match rng.below(3) {
                0 if theirs.len() > 1 => drop(theirs.remove(rng.below(theirs.len()))),
                1 => theirs.insert(rng.below(theirs.len() + 1), 1000 + new),
                _ => {
                    let moved = theirs.remove(rng.below(theirs.len()));
                    theirs.insert(rng.below(theirs.len() + 1), moved);
                }
            }
        }
        // (Past the bound only lines that say the same are one.)
        let (indent, more) = [("  ", ""), ("", " (Mon)"), ("\t", " (Mon)")][if long { 0 } else { rng.below(3) }];
        let grown = [" before the party", " before the big party on Sunday", " before the big party on Sunday with all of them"][seed as usize % 3];
        let more = |n: usize| if grows && n < 1000 { grown } else { more };
        let note = |of: &[usize], line: &dyn Fn(usize) -> String| of.iter().map(|n| line(*n)).collect::<Vec<_>>();
        let was = note(&base, &|n| format!("- [ ] {}", task(n)));
        let mine = note(&base, &|n| format!("- [{}] {}", if ticked.contains(&n) { "x" } else { " " }, task(n)));
        let other = note(&theirs, &|n| format!("{indent}- [ ] {}{}", task(n), more(n)));
        for (a, b) in [(&mine, &other), (&other, &mine)] {
            let out: Vec<String> = merge(&was, a, b, Clash::Both).into_iter().map(|l| l.text).collect();
            let told = || format!("seed {seed}: {was:?}\n{a:?}\n{b:?}\n{out:?}");
            let is = |line: &str, n: usize| line.trim_start().strip_suffix(more(n)).unwrap_or(line.trim_start()).get(6..) == Some(&task(n));
            for line in out.iter().filter(|l| l.contains("[x]")) {
                let of = base.iter().find(|n| is(line, **n));
                assert!(of.is_none_or(|n| ticked.contains(n)), "{line:?} was never ticked, {}", told());
                let gone = ticked.iter().any(|n| !theirs.contains(n));
                assert!(of.is_some() || gone, "{line:?} is new, {}", told());
            }
            for n in ticked.iter().filter(|n| theirs.contains(n)) {
                assert!(out.iter().any(|l| l.contains("[x]") && is(l, *n)), "{n} lost its tick, {}", told());
            }
        }
    }
}
