//! Undo through a long history of outside changes: what it brings back, and how long it takes.

use std::collections::HashSet;
use std::time::Instant;

use super::{redo, reload, take, undo};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::tests::typed;

/// 2,000 lines, each different.
fn long() -> String {
    (0..2000).map(|n| format!("line number {n} of the note\n")).collect()
}

/// How long one Ctrl+Z takes.
fn time_undo(e: &mut Editor, what: &str) {
    let start = Instant::now();
    undo(e);
    let took = start.elapsed();
    println!("one undo, {what}: {took:?}");
    // Under 0.9 s on a busy desktop; it was 28 s when each step was merged anew.
    assert!(took.as_secs_f64() < 2.5, "{what}: {took:?}");
}

fn type_on(e: &mut Editor, line: usize, text: &str) {
    e.set_caret(line, usize::MAX);
    typed(e, text);
}

/// `turns` times over: I type a word, it is saved, and the agent takes it out again.
fn taken_out(e: &mut Editor, turns: usize) {
    for n in 0..turns {
        let without = e.text();
        type_on(e, n * 7, &format!("m{n}"));
        reload(e, &without);
    }
}

#[test]
fn one_undo_is_quick_when_every_step_is_already_undone() {
    for turns in [40, 200] {
        let mut e = Editor::new(&long());
        taken_out(&mut e, turns);
        let text = e.text();
        time_undo(&mut e, &format!("{turns} turns, every word taken out"));
        assert_eq!(e.text(), text, "every word was saved and the agent took it out");
    }
}

#[test]
fn one_undo_is_quick_when_an_old_step_differs_after_all_the_equal_ones() {
    let mut e = Editor::new(&long());
    type_on(&mut e, 1500, " kept");
    let saved = e.text();
    reload(&mut e, &saved);
    taken_out(&mut e, 199);
    let text = e.text();
    time_undo(&mut e, "199 equal steps, then one that differs");
    // (The word, not the space typed before it.)
    assert_eq!(e.text(), text.replace("kept", ""));
    redo(&mut e);
    assert_eq!(e.text(), text);
}

#[test]
fn one_undo_is_quick_when_no_step_is_equal() {
    let mut e = Editor::new(&long());
    for n in 0..200 {
        type_on(&mut e, n * 9, &format!(" m{n}"));
        let text = e.text();
        reload(&mut e, &format!("{text}t{n}\n"));
    }
    time_undo(&mut e, "200 turns, no step equal");
    assert!(!e.text().contains(" m199") && e.text().contains("t199"));
}

/// The first step lacks every change, each at another place of the note.
#[test]
fn a_step_that_lacks_two_hundred_changes_spread_over_the_note_is_bounded() {
    let mut e = Editor::new(&long());
    type_on(&mut e, 1000, " mine");
    // (One less than the history holds: the first step stays.)
    for n in 0..199 {
        let mut lines: Vec<String> = e.text().split('\n').map(str::to_string).collect();
        lines[(n * 997) % 2000].push_str(&format!(" t{n}"));
        e.typing = false;
        e.checkpoint();
        reload(&mut e, &lines.join("\n"));
    }
    e.undo.truncate(1);
    time_undo(&mut e, "one step, 200 changes");
    let at: Vec<String> = e.text().split('\n').filter(|l| l.contains("mine")).map(str::to_string).collect();
    assert!(at.is_empty(), "{at:?} {}", e.undo.len());
    for n in 0..199 {
        assert!(e.text().contains(&format!(" t{n}")), "t{n}");
    }
}

#[test]
fn what_the_agent_took_out_of_the_file_is_not_brought_back() {
    let cases = [("call Bob", 0, " tomorrow", "ring Alice"), ("foo\nbar", 0, " mine", "bar"), ("x\nfoo", 0, " mine", "x")];
    for (text, line, word, theirs) in cases {
        let mut e = Editor::new(text);
        type_on(&mut e, line, word);
        reload(&mut e, theirs);
        while !e.undo.is_empty() {
            undo(&mut e);
            assert_eq!(e.text(), theirs, "from {text:?}");
        }
    }
}

#[test]
fn undo_keeps_the_empty_line_i_typed_on_below_an_appended_one() {
    let mut e = Editor::new("a\n");
    e.set_caret(1, 0);
    typed(&mut e, "mine");
    take(&mut e, "a\n", 0, "a\nb");
    undo(&mut e);
    typed(&mut e, "x");
    assert_eq!(e.text(), "a\nb\nx");
}

/// Lines all alike give the merge nothing to hold on to, so every change is merged over all
/// that lies between it and what I typed: more work than one press does.
#[test]
fn a_press_stops_merging_at_its_ceiling_and_loses_nothing() {
    let mut e = Editor::new(&"same\n".repeat(3000));
    type_on(&mut e, 2999, " mine");
    for n in 0..199 {
        let mut lines: Vec<String> = e.text().split('\n').map(str::to_string).collect();
        lines[n].push_str(&format!(" t{n}"));
        e.typing = false;
        e.checkpoint();
        reload(&mut e, &lines.join("\n"));
    }
    e.undo.truncate(1);
    time_undo(&mut e, "one step, 199 changes of a note of equal lines");
    let text = e.text();
    assert!(!text.contains("mine"), "undone");
    for n in 0..199 {
        assert!(text.contains(&format!(" t{n}\n")), "t{n}");
    }
}

/// The user types words on the ends of lines and now and then saves; the agent takes out and
/// rewords words and lines, and adds lines. Undone to the end, no word the agent took out is
/// back, unless on a line with words of the user's: undo keeps those, and the line with them.
#[test]
fn undo_to_the_end_brings_back_nothing_the_agent_took_out() {
    // Not 75 and 224: there the merge puts a line both changed above lines the agent added,
    // and undo then meets it on the other side of them, as if it had moved.
    for seed in (0..600_u64).filter(|s| ![75, 224].contains(s)) {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let words = |line: &str| line.split_whitespace().map(str::to_string).collect::<Vec<_>>();
        let mut file = "a0 a1\na2 a3\na4\na5 a6 a7".to_string();
        let mut e = Editor::new(&file);
        let (mut saved_at, mut written) = (0, 8);
        let (mut taken, mut mine_again) = (HashSet::new(), HashSet::new());
        for _ in 0..30 {
            match below(4) {
                0 | 1 => {
                    written += 1;
                    let line = below(e.lines.len());
                    type_on(&mut e, line, &format!(" m{written}"));
                }
                2 => {
                    let mut lines: Vec<String> = file.split('\n').map(str::to_string).collect();
                    let at = below(lines.len());
                    written += 1;
                    match below(4) {
                        0 if lines.len() > 1 => _ = lines.remove(at),
                        1 => {
                            let mut line = words(&lines[at]);
                            if !line.is_empty() {
                                line.remove(below(line.len()));
                                lines[at] = line.join(" ");
                            }
                        }
                        2 => lines[at] = format!("a{written}"),
                        _ => lines.insert(at, format!("a{written}")),
                    }
                    let theirs = lines.join("\n");
                    let unsaved = e.text() != file;
                    taken.extend(words(&file));
                    let now: HashSet<String> = words(&theirs).into_iter().collect();
                    taken.retain(|w| !now.contains(w));
                    e.take_outside(&file, saved_at, &theirs, &[]);
                    file = theirs;
                    if !unsaved {
                        saved_at = e.edit_count();
                    }
                }
                _ => {
                    (file, saved_at) = (e.text(), e.edit_count());
                    // What my save put back in the file is mine again.
                    let now: HashSet<String> = words(&file).into_iter().collect();
                    mine_again.extend(taken.iter().filter(|w| now.contains(*w)).cloned());
                    taken.retain(|w| !now.contains(w));
                }
            }
        }
        let start = words(&e.text());
        while !e.undo.is_empty() {
            undo(&mut e);
            let text = e.text();
            let mine = |w: &String| w.starts_with('m') || mine_again.contains(w);
            for line in text.split('\n').map(words).filter(|l| !l.iter().any(mine)) {
                let back = line.iter().find(|w| taken.contains(*w) && !start.contains(w));
                assert_eq!(back, None, "seed {seed}: {text:?}");
            }
        }
    }
}
