mod again;
mod random;

use super::{Clash, Line, began_from, merge, merge_texts, place, words::col_in};

fn lines(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

fn merged(base: &str, mine: &str, theirs: &str, clash: Clash) -> Vec<Line> {
    merge(&lines(base), &lines(mine), &lines(theirs), clash)
}

fn text(lines: &[Line]) -> String {
    lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join("\n")
}

/// Each `(base, mine, theirs, merged)`.
#[track_caller]
fn check(cases: &[(&str, &str, &str, &str)]) {
    for (base, mine, theirs, want) in cases {
        assert_eq!(merge_texts(base, mine, theirs), *want, "base {base:?} mine {mine:?} theirs {theirs:?}");
    }
}

#[test]
fn both_edits_go_into_one_line() {
    check(&[("- [ ] buy milk\n", "- [x] buy milk\n", "- [ ] buy oat milk\n", "- [x] buy oat milk\n")]);
}

#[test]
fn the_same_words_changed_by_both_keep_both_lines() {
    check(&[("a\nx\nb", "a\ny\nb", "a\nz\nb", "a\ny\nz\nb")]);
}

#[test]
fn changes_of_different_lines_are_each_in_place() {
    check(&[("a\nb\nc\n", "A\nb\nc\nmine\n", "top\na\nb\nC\n", "top\nA\nb\nC\nmine\n")]);
}

#[test]
fn an_edited_line_stays_when_the_other_side_takes_it_out() {
    check(&[
        ("a\nbuy milk\nc", "a\nbuy oat milk\nc", "a\nc", "a\nbuy oat milk\nc"),
        ("a\nbuy milk\nc", "a\nc", "a\nbuy oat milk\nc", "a\nbuy oat milk\nc"),
    ]);
}

#[test]
fn a_word_appended_and_another_word_edited() {
    check(&[("buy milk today", "buy milk today please", "buy oat milk today", "buy oat milk today please")]);
    check(&[("call Ann today", "call Bob today", "call Ann today please", "call Bob today please")]);
}

#[test]
fn a_line_added_by_both_at_one_place_is_there_once() {
    check(&[
        ("a\nc", "a\nb\nc", "a\nb\nc\nd", "a\nb\nc\nd"),
        ("a\nc", "a\nb\nc\nd", "a\nb\nc", "a\nb\nc\nd"),
        ("a\nc", "z\na\nb\nc", "a\nb\nc", "z\na\nb\nc"),
    ]);
}

#[test]
fn items_appended_by_both_are_mine_first_whatever_ends_in_a_newline() {
    for n in 0..8 {
        let end = |bit: usize| if n & bit == 0 { "" } else { "\n" };
        let (base, mine, theirs) = (format!("- a{}", end(1)), format!("- a\n- m{}", end(2)), format!("- a\n- t{}", end(4)));
        let got = merge_texts(&base, &mine, &theirs);
        assert_eq!(got.trim_end_matches('\n'), "- a\n- m\n- t", "base {base:?} mine {mine:?} theirs {theirs:?}");
        assert!(!got.ends_with("\n\n"), "{got:?}");
    }
}

#[test]
fn a_final_newline_is_as_whoever_changed_it_left_it() {
    check(&[
        ("a", "a\n", "A", "A\n"),
        ("a", "A", "a\n", "A\n"),
        ("a\n", "a", "A\n", "A"),
        ("a\n", "A\n", "a", "A"),
        // Enter at the end while an agent appends: no blank line is left between.
        ("- a", "- a\n", "- a\n- t", "- a\n- t\n"),
    ]);
}

#[test]
fn empty_texts() {
    check(&[
        ("", "", "", ""),
        ("", "m", "", "m"),
        ("", "", "t", "t"),
        ("", "m", "t", "m\nt"),
        ("", "m\n", "t\n", "m\nt\n"),
        ("", "", "t\n", "t\n"),
        ("x", "", "x", ""),
        ("x", "x", "", ""),
        ("x", "", "", ""),
        ("x\n", "", "x\n", ""),
        ("x", "", "y", "y"),
        ("x", "y", "", "y"),
        ("x\n", "", "x\ny\n", "y\n"),
    ]);
}

#[test]
fn the_same_line_many_times() {
    let five = ["- [ ] todo"; 5].join("\n");
    let ticked = |at: usize| {
        let mut note = lines(&five);
        note[at] = "- [x] todo".into();
        note.join("\n")
    };
    let both = "- [ ] todo\n- [x] todo\n- [ ] todo\n- [x] todo\n- [ ] todo";
    check(&[(&five, &ticked(1), &ticked(3), both), (&five, &ticked(3), &ticked(1), both)]);
    let added = format!("{five}\n- [ ] todo");
    check(&[(&five, &ticked(0), &added, &format!("{}\n- [ ] todo", ticked(0))), (&five, &added, &ticked(4), &format!("{}\n- [ ] todo", ticked(4)))]);
}

#[test]
fn runs_of_blank_lines() {
    check(&[
        ("a\n\n\n\nb", "A\n\n\n\nb", "a\n\n\n\nB", "A\n\n\n\nB"),
        ("a\n\n\nb", "a\n\n\n\nb", "a\n\n\nB", "a\n\n\n\nB"),
        ("a\n\n\nb", "a\n\nb", "A\n\n\nb", "A\n\nb"),
    ]);
}

#[test]
fn the_title_and_the_body() {
    check(&[
        ("# One\n\nbody", "# Two\n\nbody", "# One\n\nbody more", "# Two\n\nbody more"),
        ("# One\n\nbody", "# Two\n\nbody", "# Three\n\nbody more", "# Two\n# Three\n\nbody more"),
    ]);
}

#[test]
fn code_blocks() {
    let base = "a\n```\nlet x = 1;\nlet y = 2;\n```\nb";
    let (mine, theirs) = ("a\n```\nlet x = 10;\nlet y = 2;\n```\nb", "a\n```\nlet x = 1;\nlet y = 20;\n```\nb");
    check(&[
        (base, mine, theirs, "a\n```\nlet x = 10;\nlet y = 20;\n```\nb"),
        ("a\nb", "a\n```\ncode\n```\nb", "a\nB", "a\n```\ncode\n```\nB"),
        ("a\nb", "A\nb", "a\nb\n```\ncode\n```", "A\nb\n```\ncode\n```"),
    ]);
}

#[test]
fn items_with_children() {
    check(&[
        ("- p\n  - one\n  - two\n- q", "- p\n  - one done\n  - two\n- q", "- q", "  - one done\n- q"),
        ("- [ ] p\n  - one\n- q", "- [x] p\n  - one\n- q", "- [ ] p\n  - one\n  - new\n- q", "- [x] p\n  - one\n  - new\n- q"),
    ]);
}

#[test]
fn a_line_one_side_deletes_and_the_other_edits() {
    let after = |mine: &str, theirs: &str| text(&merged("a\nbuy milk\nc", mine, theirs, Clash::Theirs));
    assert_eq!(after("a\nbuy oat milk\nc", "a\nc"), "a\nc");
    assert_eq!(after("a\nc", "a\nbuy oat milk\nc"), "a\nbuy oat milk\nc");
}

#[test]
fn carriage_returns() {
    check(&[("a\r\nb\r\n", "a\nB\n", "A\r\nb\r\n", "A\nB\n"), ("a\nb", "a\nb\nm", "t\r\na\r\nb", "t\na\nb\nm")]);
}

#[test]
fn non_ascii_words() {
    check(&[
        ("café 🎉 naïve grün", "café 🎉 naïve grün ünd", "crème 🎉 naïve grün", "crème 🎉 naïve grün ünd"),
        ("- 🥛 milch", "- 🥛 Milch", "- 🍞 milch", "- 🍞 Milch"),
    ]);
}

#[test]
fn a_section_moved_while_a_line_outside_it_is_edited() {
    let base = "# A\n- a\n# B\n- b\n# C\n- c";
    let mine = "# A\n- a\n# B\n- b\n# C\n- c done";
    check(&[(base, mine, "# B\n- b\n# A\n- a\n# C\n- c", "# B\n- b\n# A\n- a\n# C\n- c done")]);
}

#[test]
fn a_save_that_landed_unseen_is_where_theirs_began() {
    for (base, tried) in [("", "hel"), ("x", "x\nhel"), ("x\n", "x\nhel")] {
        let mine = format!("{tried}lo");
        let tried = [tried.to_string()];
        for theirs in [tried[0].clone(), format!("{}\n- agent", tried[0]), format!("{}\n- agent\n", tried[0])] {
            let from = began_from(base, &tried, &theirs);
            assert_eq!(from, tried[0], "base {base:?} theirs {theirs:?}");
            let got = merge_texts(from, &mine, &theirs);
            assert_eq!(got, theirs.replacen("hel", "hello", 1), "base {base:?} theirs {theirs:?}");
        }
    }
}

#[test]
fn a_save_that_did_not_land_leaves_the_base() {
    let tried = ["a\nhel".to_string()];
    assert_eq!(began_from("a", &tried, "a"), "a");
    assert_eq!(began_from("a", &tried, "a\n- agent"), "a");
    // Only a newline was tried: theirs hasn't got it, then has.
    let newline = ["a\n".to_string()];
    assert_eq!(began_from("a", &newline, "a"), "a");
    assert_eq!(began_from("a", &newline, "a\n"), "a\n");
    assert_eq!(began_from("a", &[], "b"), "a");
}

#[test]
fn a_caret_stays_on_its_word() {
    let mine = lines("one two three");
    for theirs in ["zero one two three", "one two three four", "two three", "one two", "ONE two 3"] {
        let out = merge(&mine, &mine, &lines(theirs), Clash::Both);
        for word in ["one", "two", "three"] {
            let Some(to) = out[0].text.find(word) else { continue };
            let from = mine[0].find(word).unwrap();
            for into in 1..=word.len() {
                assert_eq!(place(&mine, &out, 0, from + into), (0, to + into), "{word} + {into} in {theirs:?}");
            }
        }
    }
    assert_eq!(col_in("é two", "ab é two", 3), 6);
}

#[test]
fn a_caret_on_a_line_theirs_deleted() {
    let base = "a\nbbb\nc";
    let mine = lines(base);
    assert_eq!(place(&mine, &merged(base, base, "a\nc", Clash::Both), 1, 2), (1, 0));
    assert_eq!(place(&mine, &merged(base, base, "a", Clash::Both), 1, 2), (0, 1));
    assert_eq!(place(&mine, &merged(base, base, "", Clash::Both), 2, 1), (0, 0));
}

/// A line that takes the place of a deleted one is not that line edited.
#[test]
fn a_line_that_replaces_another_is_no_edit_of_it() {
    check(&[
        ("- [ ] buy milk", "- [x] buy milk", "- [ ] call Bob", "- [x] buy milk\n- [ ] call Bob"),
        ("a\n- call Bob\nb", "a\n- call Bob about the invoice\nb", "a\n- water plants\nb", "a\n- call Bob about the invoice\n- water plants\nb"),
        ("a\nfoo\nb", "a\nfoo bar\nb", "a\n\nb", "a\nfoo bar\n\nb"),
        ("buy milk", "call Bob", "buy oat milk", "call Bob\nbuy oat milk"),
        ("buy milk and eggs", "call the plumber now", "buy milk and brown eggs", "call the plumber now\nbuy milk and brown eggs"),
        ("- [ ] buy milk\n- [ ] eggs", "- [x] buy milk\n- [ ] eggs", "- [ ] buy fresh milk\n- [ ] eggs", "- [x] buy fresh milk\n- [ ] eggs"),
    ]);
}

#[test]
fn the_same_place_changed_differently_keeps_both_lines() {
    check(&[
        ("at 5", "at 30", "at 4:30", "at 30\nat 4:30"),
        ("due Friday", "due Monday", "due Tuesday, not Monday", "due Monday\ndue Tuesday, not Monday"),
        ("foo", "foo a", "foo a whole new", "foo a\nfoo a whole new"),
    ]);
}

#[test]
fn no_words_are_glued_together() {
    check(&[
        ("- buy ", "- buy milk", "- buy", "- buy milk"),
        ("- buy", "- buy ", "- buy milk", "- buy milk "),
        ("- ", "- milk", "-", "- milk"),
        ("one two", "one", "one two!", "one!"),
        ("one two three", "one two", "one two three four", "one two four"),
        ("a ", "a m9 ", "a  t8", "a m9 \na  t8"),
        // A heading's mark and the word after it: mine joined the lines.
        ("# a\n b", "# b", "# a\nt8  b", "# t8  b"),
        // A mark that belongs right at the word stays there.
        ("see foo", "see (foo", "see food", "see (food"),
        ("a foo baz", "a bar baz", "a foo, baz", "a bar, baz"),
    ]);
    assert_eq!(text(&merged("# a\n b", "# b", "# a\nt8 b", Clash::Theirs)), "# t8 b");
}

#[test]
fn a_line_added_by_both_is_there_once_beside_others() {
    check(&[
        ("a\n", "a\n- X\n- m\n", "a\n- X\n- t\n", "a\n- X\n- m\n- t\n"),
        ("a\n", "a\n- m\n- X\n", "a\n- t\n- X\n", "a\n- m\n- t\n- X\n"),
        ("a\n", "a\n\n# X\n\nm\n", "a\n\n# X\n\nt\n", "a\n\n# X\n\nm\nt\n"),
        ("a", "a\n```sh\nmake m\n```", "a\n```sh\nmake t\n```", "a\n```sh\nmake m\n```\n```sh\nmake t\n```"),
    ]);
}

#[test]
fn both_change_the_title() {
    check(&[
        ("# Plan\n\nbody\n", "# Road map\n\nbody\n", "# Goals\n\nbody\n", "# Road map\n# Goals\n\nbody\n"),
        ("# Plan\n\nbody\n", "# Plan B\n\nbody\n", "# Plan C\n\nbody\n", "# Plan B\n# Plan C\n\nbody\n"),
    ]);
}

#[test]
fn a_save_that_landed_is_told_from_one_that_did_not() {
    let of = |tried: &[&str]| tried.iter().map(|t| t.to_string()).collect::<Vec<_>>();
    // The very text comes before a later one with fewer lines.
    let tried = of(&["a\nb\nc\n", "a\nb\n"]);
    assert_eq!(began_from("a\n", &tried, "a\nb\nc\n"), "a\nb\nc\n");
    // A line theirs edited wasn't taken out by a save of mine.
    let tried = of(&["a\nb"]);
    assert_eq!(began_from("a\nX\nb", &tried, "a\nX y\nb"), "a\nX\nb");
    assert_eq!(began_from("a\nX\nb", &tried, "a\nb\nnew"), "a\nb");
}

#[test]
fn a_caret_keeps_its_characters() {
    assert_eq!(col_in("\u{4eca}\u{65e5}\u{306f}\u{6674}\u{308c}", "\u{6ce8}\u{4eca}\u{65e5}\u{306f}\u{6674}\u{308c}", 5), 6);
    assert_eq!(col_in("hello", "well, hello", 5), 11);
    assert_eq!(col_in("teh cat", "the cat", 1), 1);
    assert_eq!(col_in("print", "sprint", 3), 4);
}
