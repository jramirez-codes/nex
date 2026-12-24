//! Rules that hold whatever is done to a note, checked over random edits, keys, clicks and touches:
//!
//! 1. every line that was in sight and still exists is still in sight;
//! 2. only a click on an arrow or dots, or putting the caret or changed text inside a fold, changes
//!    what is folded;
//! 3. what was typed is drawn;
//! 4. a release never acts on a line other than the one pressed;
//! 5. a link opens once for a Ctrl+press on it or one finger tap on it, and for nothing else; then
//!    the caret, selection and text stay.
//!
//! The same seeds run each time. `NOTE_RULE_SEEDS=2000` runs more of them, and
//! `NOTE_RULE_SEED=17` only that one, printing its steps.
//!
//! `random` makes the notes and the places clicked, `run` and `gesture` do things to a note, and
//! `checks` has the rules, checked after each. Start with `run`.

mod checks;
mod finding;
mod gesture;
pub(super) mod random;
mod run;

pub(super) use random::Rng;

use crate::project_notes::editor::tests::rules::checks::State;
use crate::project_notes::editor::tests::rules::run::Run;

/// How many seeds a test run tries, and how many things each does to its note.
const SEEDS: u64 = 160;
const STEPS: usize = 24;

/// Do things to the note of `seed`; how many links that opened.
fn run(seed: u64) -> usize {
    // (Shown only when the seed fails.)
    let mut run = Run::new(seed);
    eprintln!(
        "seed {seed}: {} wide, zoom {}, touch {}, folded {:?}\n{}",
        run.rig.width,
        run.rig.zoom,
        run.rig.touch,
        State::of(&run.e).hidden,
        run.e.text()
    );
    for _ in 0..STEPS {
        run.step();
    }
    run.rig.opened.len()
}

/// A quarter of the seeds, so the quarters run beside each other.
fn quarter(q: u64) {
    let number = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    if let Some(seed) = number("NOTE_RULE_SEED") {
        if seed % 4 == q {
            run(seed);
        }
        return;
    }
    let seeds = number("NOTE_RULE_SEEDS").unwrap_or(SEEDS);
    let opened: usize = (0..seeds).filter(|s| s % 4 == q).map(run).sum();
    eprintln!("{opened} links opened");
    // (A few seeds can go without.)
    assert!(opened > 0 || seeds < SEEDS, "no link was opened, so rule 5 checked nothing");
}

#[test]
fn the_rules_hold_1() {
    quarter(0);
}

#[test]
fn the_rules_hold_2() {
    quarter(1);
}

#[test]
fn the_rules_hold_3() {
    quarter(2);
}

#[test]
fn the_rules_hold_4() {
    quarter(3);
}
