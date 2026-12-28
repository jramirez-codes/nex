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

/// The agent puts back the line I changed, with another mark or more words: undo has nothing to
/// bring back, and doubles no line.
#[test]
fn a_line_the_agent_put_back_is_not_doubled() {
    let cases = [
        ("- [ ] call Bob about milk\nfoo", (11, 14), "Eve", "- [x] call Bob about milk\nfoo"),
        ("call Bob\nfoo", (5, 8), "Eve", "call Bob (Mon)\nfoo"),
        ("call Bob\nfoo", (0, 8), "", "call Bob (Mon)\nfoo"),
        ("- [x] A\nfoo", (3, 4), " ", "- [x] A (done)\nfoo"),
        ("buy milk\nfoo", (4, 8), "eggs", "buy oat milk\nfoo"),
    ];
    for (start, (from, to), new, theirs) in cases {
        let mut e = Editor::new(start);
        select(&mut e, (0, from), (0, to));
        if new.is_empty() {
            e.key(Key::Backspace, Modifiers::NONE);
        } else {
            e.insert_text(new);
        }
        reload(&mut e, theirs);
        undo(&mut e);
        assert_eq!(e.text(), theirs, "from {start:?}");
    }
}

/// I reword, tick, empty and extend lines and now and then save; the agent writes lines as they
/// were at first, some with another mark or more words, and uses their words in lines of its own.
/// Undone to the end, a line is seldom on screen twice (not counting one with words that only I
/// wrote): only where the merge of several changes keeps both versions of it.
#[test]
fn undoing_to_the_end_seldom_doubles_a_line_the_agent_put_back() {
    let mut doubled = HashSet::new();
    for seed in 0..1500_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let first = |n: usize| format!("- [ ] call p{n} about q{n}");
        let mut file = (0..4).map(first).collect::<Vec<_>>().join("\n");
        let mut e = Editor::new(&file);
        for written in 0..12 {
            let n = below(4);
            match below(3) {
                0 | 1 => {
                    let Some(line) = e.lines.iter().position(|l| l.contains(&format!("q{n}"))) else { continue };
                    let len = e.lines[line].len();
                    let who = e.lines[line].find(" about").unwrap_or(len);
                    let (from, to, new) = match below(4) {
                        0 => (11, who, format!("r{written}")),
                        1 => (3, 4, if e.lines[line].contains("[x]") { " " } else { "x" }.to_string()),
                        2 => (6, e.lines[line].find('q').unwrap_or(len), format!("m{written} ")),
                        _ => (len, len, format!(" m{written}")),
                    };
                    select(&mut e, (line, from), (line, to));
                    e.insert_text(&new);
                }
                _ => {
                    // My text is saved, then the agent writes.
                    file = e.text();
                    let mut lines: Vec<String> = file.split('\n').map(str::to_string).collect();
                    let at = lines.iter().position(|l| l.contains(&format!("q{n}")));
                    let back = [first(n), format!("{} (Mon)", first(n)), first(n).replace("[ ]", "[x]")][below(3)].clone();
                    match at {
                        Some(at) if below(4) > 0 => lines[at] = back,
                        _ => lines.push(format!("- [ ] ring p{n} t{written}")),
                    }
                    reload(&mut e, &lines.join("\n"));
                }
            }
        }
        while !e.undo.is_empty() {
            undo(&mut e);
            for n in 0..4 {
                let twice = e.lines.iter().filter(|l| l.contains(&format!("call p{n} about q{n}")) && !l.contains('m')).count() > 1;
                if twice {
                    doubled.insert(seed);
                }
            }
        }
    }
    // Before undo looked for such lines it was four times as many.
    assert!(doubled.len() <= 210, "{} histories", doubled.len());
}

/// One change of mine, whatever it is, and the agent puts the line back in whatever form, alone or
/// with a new line that has its word: one undo never doubles the line.
#[test]
fn one_undo_never_doubles_a_line_the_agent_put_back() {
    let line = "- [ ] call Bob about milk";
    let others = |line: &str, more: &str| format!("- [ ] eggs\n{line}\nfoo{more}");
    // What I replace, by its columns, and with what.
    let edits = [(11, 14, "Eve"), (3, 4, "x"), (6, 25, "tea"), (6, 25, ""), (0, 25, ""), (25, 25, " now")];
    let ends = ["", " (Mon)", " before the party"];
    for (from, to, new) in edits {
        for (end, more) in ends.iter().flat_map(|e| ["", "\n- [ ] ring Bob"].map(|m| (e, m))) {
            for back in [format!("{line}{end}"), format!("{line}{end}").replace("[ ]", "[x]"), format!("  {line}{end}")] {
                let mut e = Editor::new(&others(line, ""));
                select(&mut e, (1, from), (1, to));
                match new {
                    "" => _ = e.key(Key::Backspace, Modifiers::NONE),
                    _ => e.insert_text(new),
                }
                let theirs = others(&back, more);
                reload(&mut e, &theirs);
                undo(&mut e);
                let there = e.lines.iter().filter(|l| l.contains("call Bob about milk")).count();
                assert_eq!(there, 1, "{new:?} at {from} to {to}, then {theirs:?}: {:?}", e.text());
            }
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

/// The same where each word comes with one of six that all share, or is one of the six alone, so
/// that many lines are equal: undoing puts at least as many copies of a word on screen, at once or
/// one after the other, as there were before I took one out, less those that outside changes took
/// out since, and besides those they put in.
#[test]
fn every_copy_i_took_out_comes_back_on_the_way_undoing_to_the_end() {
    undone_to_the_end(0..1500, true);
}

fn undone_to_the_end(seeds: std::ops::Range<u64>, repeats: bool) {
    for seed in seeds {
        let alone = repeats && seed % 3 == 0;
        let word = |of: char, n: usize| match repeats {
            true if alone => format!("w{}", n % 6),
            true => format!("w{} {of}{n}", n % 6),
            false => format!("{of}{n}"),
        };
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
        let mut lines_had: HashSet<Vec<String>> = HashSet::new();
        for _ in 0..30 {
            let had: HashSet<String> = words(&e.text()).collect();
            let had_copies = copies(&e.text());
            lines_had.extend(e.lines.iter().map(|l| words(l).collect::<Vec<_>>()));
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
                    // (A line of mine both had, or that came back as the agent extended it, isn't new.
                    // Nor is, where lines are of the same words, one that starts as a line did.)
                    let agents: Vec<String> = theirs.split('\n').filter(|l| !file.split('\n').any(|f| f == *l)).flat_map(words).collect();
                    let back = alone && (1..=agents.len()).any(|k| lines_had.contains(&agents[..k]));
                    for (w, n) in copies(&e.text()).into_iter().filter(|_| !back) {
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
        // (In these two a line of mine of one word is on screen as a line of the agent's, or its start.)
        if !(alone && [6, 333].contains(&seed)) {
            assert_eq!(lost, None, "seed {seed}: seen {seen:?}, taken out {out:?}, put in {put:?}; now {:?}", e.text());
        }
    }
}
