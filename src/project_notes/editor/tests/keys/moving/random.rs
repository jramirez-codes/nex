//! Random notes under random moves, and what must hold of every one.

use egui::Key;

use super::super::super::{CTRL, rules::Rng};
use super::{ALT, down, undo, up};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::fold::{fold_range, indent_of};
use crate::project_notes::editor::model::{self, LineKind, Pos};

/// A random note: fenced blocks closed and left open, under bullets too; half of them end in a
/// newline, and some in blank lines.
fn note(rng: &mut Rng) -> String {
    let mut lines: Vec<String> = Vec::new();
    for i in 0..2 + rng.below(10) {
        let pad = rng.pick(&["", "  ", "    ", "\t"]);
        let level = rng.pick(&["#", "##", "###"]);
        match rng.below(15) {
            0 => lines.push(format!("{level} h{i}")),
            // Neighbouring headings with a body.
            1 => lines.extend([format!("{level} g{i}"), format!("y{i}"), format!("{level} k{i}"), format!("z{i}")]),
            2 | 3 => lines.push(format!("{pad}- b{i}")),
            4 => lines.push(format!("{pad}- [ ] t{i}")),
            5 => lines.push(format!("{pad}{i}. n{i}")),
            // Empty lines, and blank ones told apart by their spaces.
            6 => lines.push(" ".repeat(rng.pick(&[0, i + 1]))),
            7 => lines.extend([format!("{pad}```f{i}"), format!("- c{i}"), format!("# d{i}"), format!("{pad}```e{i}")]),
            // A block still being typed under a bullet.
            8 if rng.below(3) == 0 => lines.extend([format!("- o{i}"), format!("  ```f{i}"), format!("  c{i}")]),
            // A section with a deeper one after it, to fold and move past one another.
            9 => lines.extend([format!("## a{i}"), format!("x{i}"), format!("# v{i}"), format!("## w{i}"), format!("u{i}")]),
            // A table, its rows not always as far in as its header.
            14 => {
                lines.push(format!("{pad}| h{i} |"));
                lines.push(format!("{}|---|", rng.pick(&[pad, ""])));
                for row in 0..1 + rng.below(2) {
                    lines.push(format!("{}| r{i}.{row} |", rng.pick(&[pad, ""])));
                }
            }
            _ => lines.push(format!("{pad}x{i}")),
        }
    }
    if rng.below(8) == 0 {
        lines.extend(["- last".to_string(), "  ```".to_string(), "  code".to_string()]);
    }
    for _ in 0..rng.pick(&[0, 0, 0, 1, 2]) {
        lines.push(String::new());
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
        0 => {
            // Headings more often than chance would.
            let headings: Vec<usize> = (0..e.lines.len()).filter(|&i| e.lines[i].starts_with('#')).collect();
            let line = if headings.is_empty() || rng.below(2) == 0 { rng.below(e.lines.len()) } else { rng.pick(&headings) };
            e.toggle_fold(line);
        }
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
    // Without a final newline, a blank line moved last gets one after it.
    let added = e.lines.len() - lines.len();
    if !newline {
        assert_eq!(added == 1, e.lines.last().is_some_and(String::is_empty), "a blank line became the newline: {context}");
    }
    assert!(added <= usize::from(!newline), "{context}");
    // Unless it is all from inside a code block, or is one fence alone, a move leaves every line
    // code or not as it was.
    let new_kinds = model::classify(&e.lines);
    let from_code = block.clone().all(|i| kinds[i] == LineKind::Code) || (block.len() == 1 && kinds[block.start] == LineKind::Fence);
    if !from_code {
        for i in 0..lines.len() {
            assert_eq!(new_kinds[now(i)].is_code_block(), kinds[i].is_code_block(), "line {i} changed: {context}");
        }
    }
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
    // Going past whole sections, it lands before a heading that was in sight, or at the end.
    let whole = block.clone().any(|i| {
        let section = || fold_range(&lines, &kinds, i).is_some_and(|r| r.end.min(len) == block.end);
        matches!(kinds[i], LineKind::Heading(_)) && folded.contains(&ids[i]) && section()
    });
    let next = now(block.end - 1) + 1;
    if whole && next < len {
        assert!(seen.contains(&e.ids[next]), "it landed before a hidden line: {context}");
    }
    // Folded headings and items in the block stay folded over the same lines, and no item loses
    // a sub-bullet. A line that was code has no say in either.
    let under = |lines: &[String], ids: &[u64], kinds: &[LineKind], i: usize| -> Vec<u64> {
        let range = fold_range(lines, kinds, i).map_or(0..0, |r| r.start..r.end.min(len));
        range.map(|j| ids[j]).collect()
    };
    let folds = e.folded_ids();
    // Lines from inside code go one by one, whatever that makes of the items around.
    for i in block.clone().filter(|&i| !from_code && kinds[i] != LineKind::Code) {
        let (was, is) = (under(&lines, &ids, &kinds, i), under(&e.lines, &e.ids, &new_kinds, now(i)));
        // (An item's lines end before the blank ones after them.)
        let ends_block = (i + 1 + was.len()..block.end).all(|j| kinds[j] == LineKind::Blank);
        // A folded list item that ends the block takes in the lines further in that it lands
        // above, and opens to keep them in sight.
        let further = |id: &u64| {
            let at = e.ids.iter().position(|x| x == id).unwrap_or(0);
            // (A fenced block or table comes whole, however its later lines are indented.)
            let within = e.lines[at].trim().is_empty() || new_kinds[at].is_code_block() || new_kinds[at].is_table();
            // Blank lines may be the block's own last ones: they are in once a line after them is.
            let after = at > now(block.end - 1) || e.lines[at].trim().is_empty();
            !was.contains(id) && after && (within || indent_of(&e.lines[at]) > indent_of(&lines[i]))
        };
        let took = ends_block && kinds[i].is_list() && is.len() > was.len() && is.starts_with(&was) && is[was.len()..].iter().all(further);
        if folded.contains(&ids[i]) {
            // The editor never leaves a whole selection out of sight: one the move put all
            // under the fold, not all under it before, opens it.
            let shut = anchor.is_some_and(|a| {
                let both = |a: Pos, b: Pos, r: Option<std::ops::Range<usize>>| r.is_some_and(|r| r.contains(&a.line) && r.contains(&b.line));
                let after = e.anchor.is_some_and(|x| both(x, e.caret, fold_range(&e.lines, &new_kinds, now(i))));
                after && !both(a, caret, fold_range(&lines, &kinds, i))
            });
            if !took && !shut {
                assert!(folds.contains(&ids[i]), "a block's fold opened: {context}");
                assert_eq!(is, was, "a fold took other lines: {context}");
            }
        } else if kinds[i].is_list() {
            if ends_block {
                assert!(is.starts_with(&was), "an item lost a line: {context}");
            } else {
                assert_eq!(is, was, "an item's lines changed: {context}");
            }
        }
    }
    // A fold outside the block opens only when the block landed in what it hides.
    for i in (0..len).filter(|i| !block.contains(i) && folded.contains(&ids[*i]) && kinds[*i] != LineKind::Code) {
        let (was, is) = (under(&lines, &ids, &kinds, i), under(&e.lines, &e.ids, &new_kinds, now(i)));
        let landed = is.contains(&ids[block.start]);
        // Or when the block left from right after it, holding what ended it (any line for a list
        // item, a heading of its level or higher for a heading), and it gained only the lines
        // that came right after the block.
        let end = i + 1 + was.len();
        let ended = match (kinds[i], kinds[block.start]) {
            (LineKind::Heading(level), LineKind::Heading(n)) => n <= level,
            (kind, _) => kind.is_list(),
        };
        let cut = ended && end <= block.start && (end..block.start).all(|j| kinds[j] == LineKind::Blank);
        let text = |id: &u64| ids.iter().position(|x| x == id).filter(|&j| kinds[j] != LineKind::Blank);
        let gained: Vec<usize> = is.iter().skip(was.len()).filter_map(text).collect();
        let next = (block.end..len).filter(|&j| kinds[j] != LineKind::Blank).take(gained.len());
        let left = cut && is.len() > was.len() && is.starts_with(&was) && gained.iter().copied().eq(next);
        assert!(new_kinds[now(i)] == LineKind::Code || folds.contains(&ids[i]) || landed || left, "another fold opened: {context}");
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
    // As after the move itself, a fold over the whole selection opens.
    in_sight(e);
    assert_eq!(held(&e.folded_ids()), held(&folds), "redo left the folds otherwise: {context}");
    assert_eq!((&e.lines, e.caret, e.anchor), (&moved.0, moved.1, moved.2), "{context}");
    // One line past plain text and back again is the text as it was.
    let plain = |i: usize| kinds[i] == LineKind::Paragraph && indent_of(&lines[i]) == 0;
    let down = now(block.start) == block.start + 1 && plain(block.end);
    let up = block.start > 0 && now(block.start) == block.start - 1 && plain(block.start - 1);
    if down || up {
        let passed = ids[if down { block.end } else { block.start - 1 }];
        // It may have made a table with the dashes it landed on, and the way back is past all of it.
        if model::classify(&e.lines).iter().zip(&e.ids).any(|(kind, id)| *id == passed && kind.is_table()) {
            return;
        }
        let (at, edits) = (e.ids.iter().position(|id| *id == passed), e.edits);
        e.key(if down { Key::ArrowUp } else { Key::ArrowDown }, ALT);
        let back = e.ids.iter().position(|id| *id == passed);
        if e.edits != edits && at.zip(back).is_some_and(|(a, b)| a.abs_diff(b) == block.len()) {
            assert_eq!(&e.lines[..lines.len()], &lines[..], "there and back: {context}");
        }
        if e.edits != edits {
            undo(e);
        }
    }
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
