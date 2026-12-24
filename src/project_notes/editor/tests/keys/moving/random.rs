//! Random notes under random moves, and what must hold of every one.

use egui::Key;

use super::super::super::{CTRL, rules::Rng};
use super::{down, undo, up};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold::fold_range;
use crate::project_notes::editor::model::{self, LineKind, Pos};

/// A random note of distinct lines, its fenced blocks closed; half of them end in a newline.
fn note(rng: &mut Rng) -> String {
    let mut lines: Vec<String> = Vec::new();
    for i in 0..2 + rng.below(10) {
        let pad = rng.pick(&["", "  ", "    ", "\t"]);
        let level = rng.pick(&["#", "##", "###"]);
        match rng.below(12) {
            0 => lines.push(format!("{level} h{i}")),
            // Neighbouring headings with a body.
            1 => lines.extend([format!("{level} g{i}"), format!("y{i}"), format!("{level} k{i}"), format!("z{i}")]),
            2 | 3 => lines.push(format!("{pad}- b{i}")),
            4 => lines.push(format!("{pad}- [ ] t{i}")),
            5 => lines.push(format!("{pad}{i}. n{i}")),
            // Blank lines told apart by their spaces.
            6 => lines.push(" ".repeat(i + 1)),
            7 => lines.extend([format!("{pad}```f{i}"), format!("- c{i}"), format!("# d{i}"), format!("{pad}```e{i}")]),
            _ => lines.push(format!("{pad}x{i}")),
        }
    }
    let end = rng.pick(&["", "\n"]);
    lines.join("\n") + end
}

fn random_pos(rng: &mut Rng, e: &Editor) -> Pos {
    let line = rng.below(e.lines.len());
    Pos::new(line, rng.below(model::line_len(&e.lines, line) + 1))
}

/// Folds, a caret and maybe a selection, at random.
fn stir(rng: &mut Rng, e: &mut Editor) {
    match rng.below(4) {
        0 => e.toggle_fold(rng.below(e.lines.len())),
        1 => {
            e.caret = random_pos(rng, e);
            e.anchor = None;
        }
        2 => {
            e.anchor = Some(random_pos(rng, e));
            e.caret = random_pos(rng, e);
        }
        _ => {}
    }
}

/// The ids of the lines in sight.
fn in_sight(e: &mut Editor) -> Vec<u64> {
    let hidden = e.hidden_lines();
    e.ids.iter().zip(hidden).filter(|(_, h)| !h).map(|(id, _)| *id).collect()
}

/// Move once and check what must hold of it.
fn check(e: &mut Editor, key: fn(&mut Editor), context: &str) {
    // Settles the folds as the move will.
    let seen = in_sight(e);
    let folded = e.folded_ids();
    let newline = e.lines.len() > 1 && e.lines.last().is_some_and(String::is_empty);
    let len = e.lines.len() - usize::from(newline);
    let (lines, ids, caret, anchor) = (e.lines.clone(), e.ids.clone(), e.caret, e.anchor);
    let kinds = model::classify(&lines);
    let hidden = e.folds.hidden(&lines, &kinds);
    let mut block = e.selected_lines();
    block.end = block.end.min(len);
    let only_the_end = block.start >= len;
    while hidden[block.start] {
        block.start -= 1;
    }
    let edits = e.edits;
    key(e);
    if e.edits == edits {
        assert_eq!((&e.lines, &e.ids), (&lines, &ids), "{context}");
        return;
    }
    assert!(!only_the_end, "{context}");
    assert!(!newline || e.lines.last().is_some_and(String::is_empty), "the final newline went: {context}");
    let new_ids = e.ids.clone();
    let now = |i: usize| new_ids.iter().position(|id| *id == ids[i]).unwrap_or_else(|| panic!("lost a line: {context}"));
    assert_eq!(e.lines.len(), lines.len(), "{context}");
    for (i, line) in lines.iter().enumerate() {
        assert_eq!(&e.lines[now(i)], line, "{context}");
    }
    // The block: the selected lines, what their items have under them and what they hide.
    for i in block.clone() {
        if kinds[i].is_list() {
            block.end = block.end.max(fold_range(&lines, &kinds, i).map_or(0, |r| r.end.min(len)));
        }
    }
    while block.clone().any(|i| kinds[i].is_list() && fold_range(&lines, &kinds, i).is_some_and(|r| r.end.min(len) > block.end)) {
        block.end += 1;
    }
    while block.end < len && hidden[block.end] {
        block.end += 1;
    }
    let first = now(block.start);
    for (k, i) in block.clone().enumerate() {
        assert_eq!(now(i), first + k, "the block came apart: {context}");
    }
    let outside: Vec<usize> = (0..lines.len()).filter(|i| !block.contains(i)).map(now).collect();
    assert!(outside.is_sorted(), "other lines changed places: {context}");
    let after = in_sight(e);
    // Only a fold on a line that was code may come back and hide what was in sight.
    let new_kinds = model::classify(&e.lines);
    let back: Vec<u64> = (0..e.lines.len())
        .filter(|&f| e.folds.is_folded(f) && ids.iter().position(|id| *id == e.ids[f]).is_some_and(|was| kinds[was] == LineKind::Code))
        .flat_map(|f| fold_range(&e.lines, &new_kinds, f).into_iter().flatten())
        .map(|i| e.ids[i])
        .collect();
    // The empty last line goes with a folded section that ends the note.
    let last = newline.then(|| ids[len]);
    assert!(seen.iter().all(|id| after.contains(id) || back.contains(id) || last == Some(*id)), "a line went out of sight: {context}");
    if anchor.is_none() {
        assert_eq!(e.ids[e.caret.line], ids[caret.line], "{context}");
        assert!(after.contains(&e.ids[e.caret.line]), "{context}");
    }
    // Folded headings and items in the block stay folded over the same lines, and no item loses
    // a sub-bullet. A line that was code has no say in either.
    let under = |lines: &[String], ids: &[u64], kinds: &[LineKind], i: usize| -> Vec<u64> {
        let range = fold_range(lines, kinds, i).map_or(0..0, |r| r.start..r.end.min(len));
        range.map(|j| ids[j]).collect()
    };
    let folds = e.folded_ids();
    // Lines taken from inside a fenced block, or one fence of its two, change what is code.
    let fences = block.clone().filter(|&i| kinds[i] == LineKind::Fence).count();
    let splits = model::block(&kinds, block.start).start < block.start || fences % 2 == 1;
    for i in block.clone().filter(|&i| !splits && kinds[i] != LineKind::Code) {
        let (was, is) = (under(&lines, &ids, &kinds, i), under(&e.lines, &e.ids, &new_kinds, now(i)));
        // A list item that lands above a line further in takes that line after its own, and
        // opens to keep it in sight.
        let took = kinds[i].is_list() && is.len() > was.len() && is.starts_with(&was);
        if folded.contains(&ids[i]) && new_kinds[now(i)] != LineKind::Code && !took {
            assert!(folds.contains(&ids[i]), "a block's fold opened: {context}");
            assert_eq!(is, was, "a fold took other lines: {context}");
        }
        if kinds[i].is_list() {
            let bullets = block.clone().filter(|&j| kinds[j].is_list() && was.contains(&ids[j]));
            for j in bullets {
                assert!(is.contains(&ids[j]), "an item lost a sub-bullet: {context}");
            }
        }
    }
    // A fold that waits in code for its fence may be lost on the way.
    let held = |of: &[u64]| -> Vec<u64> {
        let code = |id: &u64| ids.iter().position(|i| i == id).is_some_and(|was| kinds[was] == LineKind::Code);
        let mut held: Vec<u64> = of.iter().copied().filter(|id| !code(id)).collect();
        held.sort_unstable();
        held
    };
    let moved = (e.lines.clone(), e.caret, e.anchor);
    undo(e);
    assert_eq!((&e.lines, &e.ids, e.caret, e.anchor), (&lines, &ids, caret, anchor), "{context}");
    assert_eq!(held(&e.folded_ids()), held(&folded), "undo left the folds otherwise: {context}");
    assert!(e.key(Key::Y, CTRL));
    assert_eq!(held(&e.folded_ids()), held(&folds), "redo left the folds otherwise: {context}");
    assert_eq!((&e.lines, e.caret, e.anchor), (&moved.0, moved.1, moved.2), "{context}");
}

#[test]
fn random_moves_keep_every_line() {
    for seed in 0..600_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let text = note(&mut rng);
        let mut e = Editor::new(&text);
        for step in 0..20 {
            stir(&mut rng, &mut e);
            let key = rng.pick(&[up as fn(&mut Editor), down]);
            let context = format!("seed {seed} step {step}: {:?} {:?} {:?}", e.lines, e.anchor, e.caret);
            check(&mut e, key, &context);
            if rng.below(6) == 0 {
                e.key(Key::Z, CTRL);
            }
        }
    }
}
