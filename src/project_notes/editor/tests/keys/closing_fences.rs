//! The third backtick of an opening fence puts the closing fence below.

use eframe::egui::Key;

use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::{LineKind, classify};
use crate::project_notes::editor::tests::rules::random::Rng;
use crate::project_notes::editor::tests::{CTRL, NONE, typed};

/// An editor on `text` with the caret at `line`, `col`, after typing `keys` a char at a time.
fn after(text: &str, line: usize, col: usize, keys: &str) -> Editor {
    let mut e = Editor::new(text);
    e.set_caret(line, col);
    typed(&mut e, keys);
    e
}

#[test]
fn the_third_backtick_adds_the_closing_fence_below() {
    let mut e = after("", 0, 0, "```");
    assert_eq!((e.text().as_str(), e.caret()), ("```\n```", (0, 3)));
    typed(&mut e, "sh");
    e.key(Key::Enter, NONE);
    typed(&mut e, "ls");
    assert_eq!(e.text(), "```sh\nls\n```");
}

#[test]
fn a_fence_committed_whole_is_closed_too() {
    for (fence, col) in [("```", 3), ("```sh", 5)] {
        let mut e = Editor::new("");
        e.insert_text(fence);
        assert_eq!((e.text(), e.caret()), (format!("{fence}\n```"), (0, col)));
    }
}

#[test]
fn one_undo_takes_both_fences_and_redo_brings_both_back() {
    let mut e = after("", 0, 0, "```");
    e.undo();
    assert_eq!(e.text(), "");
    e.key(Key::Y, CTRL);
    assert_eq!(e.text(), "```\n```");
}

#[test]
fn the_closing_fence_has_the_opening_ones_indent() {
    let e = after("", 0, 0, "    ```");
    assert_eq!((e.text().as_str(), e.caret()), ("    ```\n    ```", (0, 7)));
}

#[test]
fn a_block_typed_above_another_is_closed_and_leaves_that_one_whole() {
    use LineKind::{Code, Fence};
    let e = after("\n```\ncode\n```", 0, 0, "```");
    assert_eq!(e.text(), "```\n```\n```\ncode\n```");
    assert_eq!(classify(&e.lines), [Fence, Fence, Fence, Code, Fence]);
}

#[test]
fn what_opens_no_block_gets_no_closing_fence() {
    assert_eq!(after("```\ncode\n", 2, 0, "```").text(), "```\ncode\n```", "it closes one");
    for keys in ["`c`", "~~~"] {
        assert_eq!(after("", 0, 0, keys).text(), keys);
    }
    assert_eq!(after("", 0, 0, "````").text(), "````\n```", "a fourth adds nothing more");
    let mut e = Editor::new("");
    e.insert_text("````");
    assert_eq!(e.text(), "````", "four at once are no fence to close");
    assert_eq!(after("text", 0, 0, "```").text(), "```text", "typed before text");
    let mut e = Editor::new("");
    e.paste("```");
    assert_eq!(e.text(), "```", "pasted");
}

#[test]
fn closing_by_hand_above_the_added_fence_leaves_one() {
    let mut e = after("", 0, 0, "```");
    e.key(Key::Enter, NONE);
    typed(&mut e, "ls");
    e.key(Key::Enter, NONE);
    typed(&mut e, "```");
    assert_eq!((e.text().as_str(), e.caret()), ("```\nls\n```", (2, 3)));
}

#[test]
fn closing_a_block_above_a_bare_one_removes_nothing() {
    let e = after("```\ncode\n\n```\n```", 2, 0, "```");
    assert_eq!(e.text(), "```\ncode\n```\n```\n```");
}

#[test]
fn backspace_on_an_empty_blocks_opening_fence_takes_both() {
    let mut e = after("", 0, 0, "```");
    e.key(Key::Backspace, NONE);
    assert_eq!((e.text().as_str(), e.caret()), ("``", (0, 2)));
    e.undo();
    assert_eq!(e.text(), "```\n```");
}

#[test]
fn backspace_over_a_space_after_the_fence_keeps_both() {
    let mut e = after("", 0, 0, "``` ");
    assert_eq!(e.text(), "``` \n```");
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "```\n```");
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "``", "the next one breaks the fence");
}

#[test]
fn backspace_leaves_a_fence_that_was_there_before() {
    // The typed fence opens onto one that was there, so none was added.
    let mut e = after("\n```\ncode", 0, 0, "```");
    assert_eq!(e.text(), "```\n```\ncode");
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "``\n```\ncode");

    let mut e = Editor::new("```\n```\ncode\n```");
    e.set_caret(0, 3);
    e.key(Key::Backspace, NONE);
    assert_eq!(e.text(), "``\n```\ncode\n```");
}

#[test]
fn backspace_deletes_one_char_when_the_block_is_not_empty_and_bare() {
    for (text, line, col, left) in [
        ("```sh\n```", 0, 5, "```s\n```"),
        ("```\nls\n```", 0, 3, "``\nls\n```"),
        ("```\n```", 1, 3, "```\n``"),
        ("```\n```\n```\n```", 1, 3, "```\n``\n```\n```"),
    ] {
        let mut e = Editor::new(text);
        e.set_caret(line, col);
        e.key(Key::Backspace, NONE);
        assert_eq!(e.text(), left, "{text:?}");
    }
}

/// Blank lines, text and whole code blocks.
fn balanced_note(rng: &mut Rng) -> String {
    let mut lines = vec![""];
    for _ in 0..rng.below(8) {
        match rng.below(3) {
            0 => lines.push(""),
            1 => lines.push(rng.pick(&["text", "# Head", "- item", "> quote", "a `c` b"])),
            _ => {
                lines.push(rng.pick(&["```", "```sh"]));
                for _ in 0..rng.below(3) {
                    lines.push(rng.pick(&["", "ls", "  x = 1"]));
                }
                lines.push("```");
            }
        }
    }
    lines.join("\n")
}

/// The blank lines that are in no code block.
fn blanks(e: &Editor) -> Vec<usize> {
    let kinds = classify(&e.lines);
    (0..kinds.len()).filter(|&i| kinds[i] == LineKind::Blank).collect()
}

#[test]
fn a_fence_typed_outside_code_changes_nothing_else() {
    for seed in [1, 0x5eed, 0xfeed_beef, 0x1234_5678_9abc] {
        let mut rng = Rng(seed);
        let mut e = Editor::new(&balanced_note(&mut rng));
        for step in 0..300 {
            let at = format!("seed {seed:#x} step {step}");
            if blanks(&e).is_empty() {
                e = Editor::new(&balanced_note(&mut rng));
            }
            let outside = blanks(&e);
            let line = outside[rng.below(outside.len())];
            e.set_caret(line, 0);
            let (before, kinds, ids) = (e.text(), classify(&e.lines), e.ids.clone());
            typed(&mut e, "```");

            let new_kinds = classify(&e.lines);
            assert_eq!(new_kinds.iter().filter(|k| **k == LineKind::Fence).count() % 2, 0, "{at}");
            assert_eq!(e.ids.len(), e.lines.len(), "{at}");
            assert_eq!(e.lines.len(), ids.len() + 1, "{at}");
            assert_eq!((e.lines[line].as_str(), e.lines[line + 1].as_str()), ("```", "```"), "{at}");
            let mut without = e.lines.clone();
            without[line].clear();
            without.remove(line + 1);
            assert_eq!(without.join("\n"), before, "{at}");
            for old in (0..ids.len()).filter(|&old| old != line) {
                let new = old + usize::from(old > line);
                assert_eq!((new_kinds[new], e.ids[new]), (kinds[old], ids[old]), "{at} line {old}");
            }
            assert_eq!(e.caret(), (line, 3), "{at}");

            match rng.below(3) {
                0 => {
                    e.undo();
                    assert_eq!(e.text(), before, "{at} undone");
                }
                1 => {
                    for _ in 0..3 {
                        e.key(Key::Backspace, NONE);
                    }
                    assert_eq!(e.text(), before, "{at} backspaced");
                }
                _ => {
                    e.key(Key::Enter, NONE);
                    typed(&mut e, "code");
                }
            }
        }
    }
}
