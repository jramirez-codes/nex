//! Undo never loses a word of mine that no outside change took out.

use std::collections::{HashMap, HashSet};

use egui::{Key, Modifiers};

use super::{reload, undo};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::Pos;

fn select(e: &mut Editor, from: (usize, usize), to: (usize, usize)) {
    e.set_caret(from.0, from.1);
    e.move_to(Pos::new(to.0, to.1), true);
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split_whitespace().map(str::to_string)
}

/// How many times each word is in `text`.
fn copies(text: &str) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    words(text).for_each(|w| *out.entry(w).or_default() += 1);
    out
}

#[test]
fn what_i_replaced_comes_back_after_the_agent_changed_another_line_and_then_mine() {
    let mut e = Editor::new("call Bob\nfoo");
    reload(&mut e, "call Bob\nfoo 2");
    select(&mut e, (0, 0), (0, 8));
    e.insert_text("Alice");
    reload(&mut e, "Alice today\nfoo 2");
    undo(&mut e);
    let text = e.text();
    assert!(text.contains("call Bob") && text.contains("today"), "{text:?}");
}

/// The word I replaced is in another line too, or in two: that is no copy of mine.
#[test]
fn what_i_replaced_comes_back_when_its_words_are_elsewhere_in_the_note() {
    let cases = [
        ("", "\nring Bob"),
        ("ring Bob\n", ""),
        ("ring Bob\n", "\nask Bob to call"),
        ("", "\ncall Bob"),
        ("call Bob\n", ""),
        ("", ""),
        ("", "\nfoo"),
    ];
    for (above, below) in cases {
        let note = |line: &str| format!("{above}{line}{below}");
        let line = above.matches('\n').count();
        // The whole line, then the one word.
        for (from, new) in [(0, "call Eve"), (5, "Eve")] {
            let mut e = Editor::new(&note("call Bob"));
            select(&mut e, (line, from), (line, 8));
            e.insert_text(new);
            reload(&mut e, &note("call Eve (Mon)"));
            undo(&mut e);
            assert_eq!(e.text(), note("call Bob\ncall Eve (Mon)"));
        }
    }
}

/// The agent takes out one "Bob" and I another: only mine comes back, whichever was first.
#[test]
fn of_two_copies_only_the_one_i_took_out_comes_back() {
    let start = "call Bob\nfoo\nring Bob";
    for agent_first in [true, false] {
        let mut e = Editor::new(start);
        if agent_first {
            reload(&mut e, "call Bob\nfoo");
        }
        select(&mut e, (0, 0), (0, 8));
        e.insert_text("call Eve");
        reload(&mut e, "call Eve (Mon)\nfoo");
        undo(&mut e);
        assert_eq!(e.text(), "call Bob\ncall Eve (Mon)\nfoo", "agent first: {agent_first}");
    }
}

/// The agent puts the word I replaced in the note itself: undo brings my line back all the same,
/// once, and redo takes it away again.
#[test]
fn what_i_replaced_comes_back_when_the_agent_adds_its_words() {
    let cases = [
        ("call Bob\nfoo", "call Eve (Mon)\nfoo\nring Bob"),
        ("call Bob\nfoo", "ring Bob\ncall Eve (Mon)\nfoo"),
        ("call Bob\nfoo", "call Eve (Mon)\nfoo Bob"),
        ("call Bob\nfoo\nask Bob", "call Eve (Mon)\nfoo\nask Bob\nring Bob"),
    ];
    for (start, theirs) in cases {
        for apart in [false, true] {
            let mut e = Editor::new(start);
            select(&mut e, (0, 0), (0, 8));
            e.insert_text("call Eve");
            if apart {
                // The agent's word comes in a change of its own first.
                reload(&mut e, &theirs.replace(" (Mon)", ""));
            }
            reload(&mut e, theirs);
            undo(&mut e);
            let wanted = theirs.replace("call Eve (Mon)", "call Bob\ncall Eve (Mon)");
            assert_eq!(e.text(), wanted, "from {start:?}, apart: {apart}");
            undo(&mut e);
            assert_eq!(e.text(), wanted, "from {start:?}, apart: {apart}");
            super::redo(&mut e);
            assert_eq!(e.text(), theirs, "from {start:?}, apart: {apart}");
        }
    }
}

/// I type, delete and replace words and whole lines and now and then save; the agent takes out,
/// rewords, extends and adds lines, mine too. Every word I took out that no outside change took
/// out is on screen at some point while undoing to the end.
#[test]
fn every_word_i_took_out_comes_back_on_the_way_undoing_to_the_end() {
    undone_to_the_end(0..1500, false);
}

/// The same where each word comes with one of six that all share: undoing puts at least as many copies of a word on screen,
/// at once or one after the other, as there were before I took one out, less those that outside
/// changes took out since, and besides those they put in.
#[test]
fn every_copy_i_took_out_comes_back_on_the_way_undoing_to_the_end() {
    undone_to_the_end(0..1500, true);
}

fn undone_to_the_end(seeds: std::ops::Range<u64>, repeats: bool) {
    for seed in seeds {
        let word = |of: char, n: usize| if repeats { format!("w{} {of}{n}", n % 6) } else { format!("{of}{n}") };
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut file = [&[0, 1][..], &[2, 3], &[4], &[5, 6, 7]].map(|l| l.iter().map(|n| word('a', *n)).collect::<Vec<_>>().join(" ")).join("\n");
        let mut e = Editor::new(&file);
        let (mut saved_at, mut written) = (0, 8);
        let (mut mine, mut theirs_out) = (HashSet::new(), HashSet::new());
        let of = |copies: &HashMap<String, usize>, w: &str| copies.get(w).copied().unwrap_or(0);
        // How many copies outside changes took out of the file and put on screen so far, and of
        // each word I took out: how many there were, and these two by then.
        let (mut out, mut put) = (HashMap::new(), HashMap::new());
        let mut copies_mine: Vec<(String, usize, usize, usize)> = Vec::new();
        for _ in 0..30 {
            let had: HashSet<String> = words(&e.text()).collect();
            let had_copies = copies(&e.text());
            let line = below(e.lines.len());
            let len = e.lines[line].len();
            // Where each word of the line is.
            let at: Vec<(usize, usize)> =
                e.lines[line].split(' ').scan(0, |col, w| Some((std::mem::replace(col, *col + w.len() + 1), w.len()))).filter(|w| w.1 > 0).collect();
            written += 1;
            match below(8) {
                0 => {
                    e.set_caret(line, len);
                    e.insert_text(&format!(" {}", word('m', written)));
                }
                1 | 2 if !at.is_empty() => {
                    let (col, len) = at[below(at.len())];
                    select(&mut e, (line, col), (line, col + len));
                    if below(2) == 0 {
                        e.insert_text(&word('m', written));
                    } else {
                        e.key(Key::Backspace, Modifiers::NONE);
                    }
                }
                3 if line + 1 < e.lines.len() => {
                    select(&mut e, (line, 0), (line + 1, 0));
                    e.key(Key::Backspace, Modifiers::NONE);
                }
                4 if len > 0 => {
                    select(&mut e, (line, 0), (line, len));
                    e.insert_text(&word('m', written));
                }
                5 | 6 => {
                    let mut lines: Vec<String> = file.split('\n').map(str::to_string).collect();
                    let at = below(lines.len());
                    match below(4) {
                        0 if lines.len() > 1 => _ = lines.remove(at),
                        1 => lines[at] = word('a', written),
                        2 => lines[at] = format!("{} {}", lines[at], word('a', written)),
                        _ => lines.insert(at, word('a', written)),
                    }
                    let theirs = lines.join("\n");
                    let (was, left) = (copies(&file), copies(&theirs));
                    for (w, n) in &was {
                        *out.entry(w.clone()).or_default() += n.saturating_sub(of(&left, w));
                    }
                    let now: HashSet<String> = words(&theirs).collect();
                    theirs_out.extend(words(&file).filter(|w| !now.contains(w)));
                    let unsaved = e.text() != file;
                    e.take_outside(&file, saved_at, &theirs, &[]);
                    // (A line of mine both had, or that came back as the agent extended it, isn't new.)
                    for (w, n) in copies(&e.text()) {
                        let new = n.saturating_sub(of(&had_copies, &w)).min(of(&left, &w).saturating_sub(of(&was, &w)));
                        *put.entry(w).or_default() += new;
                    }
                    file = theirs;
                    if !unsaved {
                        saved_at = e.edit_count();
                    }
                    continue;
                }
                _ => (file, saved_at) = (e.text(), e.edit_count()),
            }
            let now: HashSet<String> = words(&e.text()).collect();
            mine.extend(had.difference(&now).cloned());
            let left = copies(&e.text());
            let fewer = had_copies.into_iter().filter(|(w, n)| left.get(w).is_none_or(|left| left < n));
            copies_mine.extend(fewer.map(|(w, n)| (w.clone(), n, of(&out, &w), of(&put, &w))));
        }
        let mut shown: HashSet<String> = words(&e.text()).collect();
        let mut seen = copies(&e.text());
        while !e.undo.is_empty() {
            let mut before = e.lines.clone();
            undo(&mut e);
            shown.extend(words(&e.text()));
            for line in &e.lines {
                match before.iter().position(|l| l == line) {
                    Some(i) => _ = before.swap_remove(i),
                    None => words(line).for_each(|w| *seen.entry(w).or_default() += 1),
                }
            }
        }
        let lost: Vec<&String> = mine.iter().filter(|w| !theirs_out.contains(*w) && !shown.contains(*w)).collect();
        assert!(lost.is_empty(), "seed {seed}: {lost:?} never came back; now {:?}", e.text());
        let lost = copies_mine.iter().find(|(w, had, o, p)| of(&seen, w) + of(&out, w) - o < *had + of(&put, w) - p);
        assert_eq!(lost, None, "seed {seed}: seen {seen:?}, taken out {out:?}, put in {put:?}; now {:?}", e.text());
    }
}
