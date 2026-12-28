//! Undo never loses a word of mine that no outside change took out.

use std::collections::HashSet;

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

/// I type, delete and replace words and whole lines and now and then save; the agent takes out,
/// rewords, extends and adds lines, mine too. Every word I took out that no outside change took
/// out is on screen at some point while undoing to the end.
#[test]
fn every_word_i_took_out_comes_back_on_the_way_undoing_to_the_end() {
    for seed in 0..1500_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut below = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        let mut file = "a0 a1\na2 a3\na4\na5 a6 a7".to_string();
        let mut e = Editor::new(&file);
        let (mut saved_at, mut written) = (0, 8);
        let (mut mine, mut theirs_out) = (HashSet::new(), HashSet::new());
        for _ in 0..30 {
            let had: HashSet<String> = words(&e.text()).collect();
            let line = below(e.lines.len());
            let len = e.lines[line].len();
            // Where each word of the line is.
            let at: Vec<(usize, usize)> =
                e.lines[line].split(' ').scan(0, |col, w| Some((std::mem::replace(col, *col + w.len() + 1), w.len()))).filter(|w| w.1 > 0).collect();
            written += 1;
            match below(8) {
                0 => {
                    e.set_caret(line, len);
                    e.insert_text(&format!(" m{written}"));
                }
                1 | 2 if !at.is_empty() => {
                    let (col, len) = at[below(at.len())];
                    select(&mut e, (line, col), (line, col + len));
                    if below(2) == 0 {
                        e.insert_text(&format!("m{written}"));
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
                    e.insert_text(&format!("m{written}"));
                }
                5 | 6 => {
                    let mut lines: Vec<String> = file.split('\n').map(str::to_string).collect();
                    let at = below(lines.len());
                    match below(4) {
                        0 if lines.len() > 1 => _ = lines.remove(at),
                        1 => lines[at] = format!("a{written}"),
                        2 => lines[at] = format!("{} a{written}", lines[at]),
                        _ => lines.insert(at, format!("a{written}")),
                    }
                    let theirs = lines.join("\n");
                    let now: HashSet<String> = words(&theirs).collect();
                    theirs_out.extend(words(&file).filter(|w| !now.contains(w)));
                    let unsaved = e.text() != file;
                    e.take_outside(&file, saved_at, &theirs, &[]);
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
        }
        let mut shown: HashSet<String> = words(&e.text()).collect();
        while !e.undo.is_empty() {
            undo(&mut e);
            shown.extend(words(&e.text()));
        }
        let lost: Vec<&String> = mine.iter().filter(|w| !theirs_out.contains(*w) && !shown.contains(*w)).collect();
        assert!(lost.is_empty(), "seed {seed}: {lost:?} never came back; now {:?}", e.text());
    }
}
