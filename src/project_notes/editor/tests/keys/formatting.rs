//! Bold, italic, links and ticking from the keyboard.

use egui::Key;

use super::super::{CTRL, rules::Rng};
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::inline::{Construct, ConstructKind};
use crate::project_notes::editor::model::marking::line_constructs;
use crate::project_notes::editor::model::{self, Pos};

/// An editor over `marked`: `|` is the caret, or `^` the anchor and `|` the caret.
fn at(marked: &str) -> Editor {
    let pos = |c: char| {
        let before = &marked[..marked.find(c)?];
        let before = before.replace(['^', '|'], "");
        let line = before.matches('\n').count();
        Some(Pos::new(line, before.rsplit('\n').next().unwrap().chars().count()))
    };
    let mut e = Editor::new(&marked.replace(['^', '|'], ""));
    e.anchor = pos('^');
    e.caret = pos('|').expect("a caret");
    e
}

/// The editor's text, marked as [`at`] reads it.
fn marked(e: &Editor) -> String {
    let mut lines: Vec<Vec<char>> = e.text().split('\n').map(|l| l.chars().collect()).collect();
    let mut marks = vec![(e.caret, '|')];
    marks.extend(e.anchor.filter(|a| *a != e.caret).map(|a| (a, '^')));
    // Back to front, so one mark doesn't move the other's column.
    marks.sort_by(|a, b| b.0.cmp(&a.0));
    for (p, c) in marks {
        lines[p.line].insert(p.col, c);
    }
    lines.into_iter().map(String::from_iter).collect::<Vec<_>>().join("\n")
}

/// `key` with Ctrl (Cmd) on `before` gives `after`, and one undo gives `before` back.
fn press(key: Key, before: &str, after: &str) -> Editor {
    let mut e = at(before);
    e.key(key, CTRL);
    assert_eq!(marked(&e), after, "{key:?} on {before:?}");
    if e.text() != at(before).text() {
        assert_eq!(e.undo.len(), 1, "one step for {before:?}");
        e.undo();
        assert_eq!(marked(&e), marked(&at(before)), "undo of {before:?}");
        e.redo();
        assert_eq!(marked(&e), after, "redo of {before:?}");
    } else {
        assert!(e.undo.is_empty(), "no step for {before:?}");
    }
    e
}

/// [`press`], then the same key again gives `back`.
fn twice(key: Key, before: &str, after: &str, back: &str) {
    let mut e = press(key, before, after);
    e.key(key, CTRL);
    assert_eq!(marked(&e), back, "{key:?} twice on {before:?}");
}

/// Both marks with their markers.
const MARKS: [(Key, &str); 2] = [(Key::B, "**"), (Key::I, "*")];

#[test]
fn a_selection_and_a_word_are_marked_and_unmarked() {
    for (key, m) in MARKS {
        let on = |s: &str| s.replace('#', m);
        for (before, after) in [
            ("a ^two words| b", "a #^two words|# b"),
            ("a |two words^ b", "a #|two words^# b"),
            // The spaces at the ends stay outside.
            ("a^ two |b", "a^ #two# |b"),
            ("one tw|o three", "one #tw|o# three"),
            ("one two| three", "one #two|# three"),
            ("one |two three", "one #|two# three"),
            ("don't_st|op", "#don't_st|op#"),
            ("über Ö^sterreich| öl", "über Ö#^sterreich|# öl"),
            ("grü|ße", "#grü|ße#"),
        ] {
            let mut e = press(key, before, &on(after));
            e.key(key, CTRL);
            assert_eq!(marked(&e), marked(&at(before)), "off again: {before:?}");
        }
    }
}

#[test]
fn an_empty_pair_goes_in_and_out() {
    for (key, m) in MARKS {
        twice(key, "a | b", &format!("a {m}|{m} b"), "a | b");
        twice(key, "- |", &format!("- {m}|{m}"), "- |");
        twice(key, "## |", &format!("## {m}|{m}"), "## |");
        // Never inside the line's marker.
        twice(key, "|- (x)", &format!("- {m}|{m}(x)"), "- |(x)");
    }
    // Three stars are both.
    press(Key::B, "a ***|*** b", "a *|* b");
    press(Key::I, "a ***|*** b", "a **|** b");
}

#[test]
fn an_empty_pair_that_reads_as_a_rule_comes_out_again() {
    twice(Key::B, "|", "**|**", "|");
    twice(Key::I, "|", "*|*", "|");
    twice(Key::B, "a\n|\nb", "a\n**|**\nb", "a\n|\nb");
    twice(Key::B, "* |", "* **|**", "* |");
    twice(Key::I, "* |", "* *|*", "* |");
    // Real rules are left alone, and so are blank lines in a selection.
    for before in ["--|-", "|***", "***|", "*|**", "___|"] {
        press(Key::B, before, before);
        press(Key::I, before, before);
    }
    press(Key::B, "^a\n\nb|", "**^a**\n\n**b|**");
}

#[test]
fn marks_that_would_not_read_back_are_not_written() {
    for key in [Key::B, Key::I] {
        for before in ["[te|xt](url)", "[text](https://exa|mple.com/a)", "`fo|o`", "`a | b`"] {
            press(key, before, before);
        }
    }
    press(Key::I, "**a ^b** c|", "**a ^b** c|");
    press(Key::B, "*a ^b* c|", "*a ^b* c|");
    press(Key::B, "^[text](url)|", "**^[text](url)|**");
    // The two stars around this caret close a bold run: they are no empty pair.
    press(Key::I, "**three in*|* x", "**three in*|* x");
    // A line that can't take the mark doesn't keep the others from losing theirs.
    press(Key::I, "*^one*\n`tw|o`", "^one\n`tw|o`");
}

#[test]
fn a_mark_comes_off_only_what_is_selected() {
    for (key, m) in MARKS {
        let on = |s: &str| s.replace('%', m);
        press(key, &on("one %^two| three% four"), &on("one ^two| %three% four"));
        press(key, &on("one %two ^three|% four"), &on("one %two% ^three| four"));
        press(key, &on("%a ^b| c%"), &on("%a% ^b| %c%"));
        press(key, &on("%ab^cd|ef%"), &on("%ab%^cd|%ef%"));
    }
    // Where what would stay doesn't read back, the whole of it comes off.
    press(Key::B, "**one *two ^three|* four**", "one *two ^three|* four");
}

#[test]
fn lines_of_a_selection_are_marked_each() {
    for (key, m) in MARKS {
        let on = |s: &str| s.replace('#', m);
        let before = "- ^one\n- [ ] two\n\n> three\n1. fo|ur";
        let after = on("- #^one#\n- [ ] #two#\n\n> #three#\n1. #fo|#ur");
        let mut e = press(key, before, &after);
        e.key(key, CTRL);
        assert_eq!(marked(&e), before);
        // A heading's marker stays out, and so does the line the selection only starts.
        let title = format!("^## {m}Title{m}\n{m}x{m}\n|y");
        twice(key, "^## Title\nx\n|y", &title, "^## Title\nx\n|y");
    }
}

#[test]
fn part_marked_is_joined() {
    for (key, m) in MARKS {
        let on = |s: &str| s.replace('#', m);
        press(key, &on("#one ^two# three| four"), &on("#one ^two three|# four"));
        press(key, &on("^a #b# c #d# e|"), &on("#^a b c d e|#"));
        // One line marked and one not: both end up marked, neither twice.
        press(key, &on("#^one#\ntwo|"), &on("#^one#\n#two|#"));
    }
}

#[test]
fn marking_joins_what_only_space_keeps_apart() {
    for (key, m) in MARKS {
        let on = |s: &str| s.replace('%', m);
        twice(key, &on("%a b% ^c|"), &on("%a b ^c|%"), &on("%a b% ^c|"));
        // What stood apart before stays joined only while it is all marked.
        twice(key, &on("^b| %c%"), &on("%^b| c%"), &on("^b| %c%"));
        twice(key, &on("%a% ^b| %c%"), &on("%a ^b| c%"), &on("%a% ^b| %c%"));
        press(key, &on("%a% x ^b| y %c%"), &on("%a% x %^b|% y %c%"));
    }
}

#[test]
fn a_caret_in_a_construct_takes_it_off() {
    press(Key::B, "a **two wo|rds** b", "a two wo|rds b");
    press(Key::B, "a **two**| b", "a two| b");
    press(Key::I, "a |*two words* b", "a |two words b");
    press(Key::B, "a __two__| b", "a two| b");
}

#[test]
fn bold_and_italic_nest_and_come_apart() {
    twice(Key::B, "*a ^word| b*", "*a **^word|** b*", "*a ^word| b*");
    twice(Key::I, "**a ^word| b**", "**a *^word|* b**", "**a ^word| b**");
    twice(Key::I, "**bo|ld**", "***bo|ld***", "**bo|ld**");
    twice(Key::B, "*it|al*", "***it|al***", "*it|al*");
}

#[test]
fn underscores_where_stars_dont_read_back() {
    // `a**b*` would not read as asked.
    let mut e = at("a*^b|");
    e.key(Key::I, CTRL);
    assert_eq!(e.text(), "a*_b_");
    let mut e = at("**x** *^y|");
    e.key(Key::B, CTRL);
    assert_eq!(e.text(), "**x** *__y__");
}

#[test]
fn a_change_that_would_be_none_records_nothing() {
    // Part of the outer bold's markers: italic over it reads back as it was.
    press(Key::I, "***bo^th***|", "***bo^th***|");
}

#[test]
fn code_blocks_are_left_alone() {
    for key in [Key::B, Key::I, Key::K] {
        press(key, "```\nwo|rd\n```", "```\nwo|rd\n```");
        press(key, "``|`\nword\n```", "``|`\nword\n```");
    }
    press(Key::B, "^a\n```\nb\n```\nc|", "**^a**\n```\nb\n```\n**c|**");
}

#[test]
fn links() {
    press(Key::K, "see ^the docs| now", "see [the docs](|) now");
    press(Key::K, "see ^the docs |now", "see [the docs](|) now");
    press(Key::K, "see do|cs now", "see [docs](|) now");
    press(Key::K, "## Tïtle|", "## [Tïtle](|)");
    press(Key::K, "a | b", "a [|]() b");
    press(Key::K, "a^  |", "a  [|]()");
    press(Key::K, "a^  |b", "a  [b](|)");
    press(Key::K, "|", "[|]()");
    press(Key::K, "- |", "- [|]()");
    // An existing link: its address is selected.
    press(Key::K, "a [te|xt](url) b", "a [text](^url|) b");
    press(Key::K, "a [text](url)| b", "a [text](^url|) b");
    press(Key::K, "a ^[text](url)| b", "a [text](^url|) b");
    press(Key::K, "**[te|xt](url)**", "**[text](^url|)**");
    press(Key::K, "[te|xt]()", "[text](|)");
    // Nothing: brackets, several lines, a rule.
    press(Key::K, "^a [b|", "^a [b|");
    press(Key::K, "^a\nb|", "^a\nb|");
    press(Key::K, "--|-", "--|-");
    // Nothing that wouldn't read as a link, or would change what else is there.
    for before in ["`fo|o`", "`a | b`", "**a ^b** c|", "[|]()", "[]|()", "[](|)"] {
        press(Key::K, before, before);
    }
    twice(Key::K, "|", "[|]()", "[|]()");
}

#[test]
fn ticking_tasks() {
    press(Key::Enter, "- [ ] a|", "- [x] a|");
    press(Key::Enter, "- [x] a|", "- [ ] a|");
    press(Key::Enter, "^- [x] a\nplain\n  - [ ] b|", "^- [x] a\nplain\n  - [x] b|");
    press(Key::Enter, "- [x] ^a\n- [x] b|", "- [ ] ^a\n- [ ] b|");
    // The line the selection only reaches the start of isn't ticked.
    press(Key::Enter, "^- [ ] a\n|- [ ] b", "^- [x] a\n|- [ ] b");
    press(Key::Enter, "plain| line", "plain| line");
    press(Key::Enter, "```\n- [ ] a|\n```", "```\n- [ ] a|\n```");
}

/// The text after pasting `text` over `before`, having checked that one undo gives it back.
fn pasted(before: &str, text: &str) -> String {
    let mut e = at(before);
    e.paste(text);
    let after = marked(&e);
    assert_eq!(e.undo.len(), 1);
    e.undo();
    assert_eq!(marked(&e), marked(&at(before)));
    after
}

#[test]
fn a_url_pasted_over_text_links_it() {
    assert_eq!(pasted("see ^the docs| now", "https://a.example/x"), "see [the docs](https://a.example/x)| now");
    assert_eq!(pasted("see |the docs ^now", " MAILTO:a@example.com\n"), "see [the docs](MAILTO:a@example.com)| now");
    assert_eq!(pasted("- ^Wiki|", "http://example.com/a_(b)"), "- [Wiki](http://example.com/a_%28b%29)|");
    assert_eq!(pasted("**^bold|**", "http://example.com"), "**[bold](http://example.com)|**");
}

#[test]
fn other_pastes_are_plain() {
    let url = "http://new.example";
    for (before, text, after) in [
        ("a ^b| c", "two\nlines", "a two\nlines| c"),
        ("a ^b| c", "plain", "a plain| c"),
        ("a ^b| c", "http://", "a http://| c"),
        ("a ^b| c", "http://x y", "a http://x y| c"),
        ("a ^http://old.example| c", url, "a http://new.example| c"),
        ("[a](^http://old.example|)", url, "[a](http://new.example|)"),
        ("[a](^old|)", url, "[a](http://new.example|)"),
        ("`x ^y| z`", url, "`x http://new.example| z`"),
        ("```\n^y|\n```", url, "```\nhttp://new.example|\n```"),
        ("a ^[b|", url, "a http://new.example|"),
        ("a^ |b", url, "ahttp://new.example|b"),
        ("^- item|", url, "http://new.example|"),
        ("a| b", url, "ahttp://new.example| b"),
        ("^a\nb|", url, "http://new.example|"),
        ("**a ^b** c|", url, "**a http://new.example|"),
        ("# ^Untitled|", url, "# http://new.example|"),
    ] {
        assert_eq!(pasted(before, text), after, "{before:?} {text:?}");
    }
}

#[test]
fn a_url_pasted_over_a_new_notes_title_replaces_it() {
    let mut e = Editor::new("# Untitled\n");
    e.caret_to_title();
    e.paste("http://new.example");
    assert_eq!(e.text(), "# http://new.example\n");
    // Elsewhere the word is linked like any other.
    assert_eq!(pasted("a\n## ^Untitled|", "http://new.example"), "a\n## [Untitled](http://new.example)|");
    assert_eq!(pasted("# ^Other|", "http://new.example"), "# [Other](http://new.example)|");
}

/// Words with nothing that is inline syntax.
const WORDS: [&str; 9] = ["one", "two", "über", "don't", "a_b", "x", ".", "->", "2"];
/// Words that are some.
const SYNTAX: [&str; 11] = [
    "**bold**",
    "*it*",
    "__b__",
    "[t](u)",
    "[two words](https://example.com/a_b)",
    "`code`",
    "`a ** b`",
    "~~gone~~",
    "***both***",
    "**two bold words**",
    "*three in italic*",
];
/// What a random line starts with.
const STARTS: [&str; 7] = ["", "", "# ", "- ", "- [ ] ", "- [x] ", "> "];

/// A random note; with `syntax`, some of its words are marked already.
fn note(rng: &mut Rng, syntax: bool) -> String {
    let mut lines = Vec::new();
    for _ in 0..1 + rng.below(5) {
        if rng.below(8) == 0 {
            lines.extend(["```".to_string(), "- [ ] code".to_string(), "```".to_string()]);
            continue;
        }
        let mut line = rng.pick(&STARTS).to_string();
        let words: Vec<&str> = (0..rng.below(5)).map(|_| if syntax && rng.below(3) == 0 { rng.pick(&SYNTAX) } else { rng.pick(&WORDS) }).collect();
        line.push_str(&words.join(" "));
        lines.push(line);
    }
    lines.join("\n")
}

/// Put the caret somewhere, sometimes with a selection.
fn aim(e: &mut Editor, rng: &mut Rng) {
    let somewhere = |e: &Editor, rng: &mut Rng| {
        let line = rng.below(e.lines.len());
        Pos::new(line, rng.below(e.lines[line].chars().count() + 1))
    };
    e.caret = somewhere(e, rng);
    e.anchor = (rng.below(2) == 0).then(|| somewhere(e, rng));
}

/// The text without what formatting may add or take, ticks aside.
fn letters(text: &str) -> String {
    text.replace("- [x] ", "- [ ] ").replace(['*', '_', '[', ']', '(', ')'], "")
}

/// Each line's constructs: kind, shown text, and a link's address or a code's content.
fn reads(e: &Editor) -> Vec<Vec<(ConstructKind, String, String)>> {
    let kinds = model::classify(&e.lines);
    let line = |(line, kind): (&String, &model::LineKind)| {
        if kind.is_code_block() {
            return Vec::new();
        }
        let found = line_constructs(line, model::marker_len(line, *kind).min(line.chars().count()));
        let chars: Vec<char> = line.chars().collect();
        let marker = |i: usize| found.iter().any(|c| c.all.contains(&i) && !c.content.contains(&i));
        let one = |c: &Construct| {
            let text = c.content.clone().filter(|&i| !marker(i)).map(|i| chars[i]).collect();
            let raw = match c.kind {
                ConstructKind::Link => chars[c.content.end..c.all.end].iter().collect(),
                ConstructKind::Code => chars[c.content.clone()].iter().collect(),
                _ => String::new(),
            };
            (c.kind, text, raw)
        };
        found.iter().map(one).collect()
    };
    e.lines.iter().zip(&kinds).map(line).collect()
}

/// Pressing `key` over and over from here doesn't pile markers up.
fn pressing_on_never_grows(e: &Editor, key: Key, context: &str) {
    let mut again = Editor::new(&e.text());
    (again.caret, again.anchor) = (e.caret, e.anchor);
    let states: Vec<String> = (0..4)
        .map(|_| {
            again.key(key, CTRL);
            marked(&again)
        })
        .collect();
    let lengths: Vec<usize> = states.iter().map(|s| s.chars().count()).collect();
    assert!(lengths[2..].iter().all(|l| *l <= lengths[0].max(lengths[1])), "{context}: {states:#?}");
}

#[test]
fn random_formatting_keeps_the_text_and_undoes() {
    for seed in 0..600u64 {
        let mut rng = Rng((seed * 0x9E37_79B9) | 1);
        let mut e = Editor::new(&note(&mut rng, true));
        for _ in 0..12 {
            aim(&mut e, &mut rng);
            let key = rng.pick(&[Key::B, Key::I, Key::K, Key::Enter]);
            let (before, ids, steps) = (e.text(), e.ids.clone(), e.undo.len());
            let context = format!("seed {seed}: {key:?} on {:?}", marked(&e));
            let mark = match key {
                Key::B => Some(ConstructKind::Bold),
                Key::I => Some(ConstructKind::Italic),
                _ => None,
            };
            let read = reads(&e);
            if mark.is_some() {
                pressing_on_never_grows(&e, key, &context);
            }
            e.key(key, CTRL);
            let after = e.text();
            for (line, (old, new)) in read.iter().zip(reads(&e)).enumerate() {
                if let Some(mark) = mark {
                    let others = |r: &[(ConstructKind, String, String)]| r.iter().filter(|c| c.0 != mark).cloned().collect::<Vec<_>>();
                    assert_eq!(others(old), others(&new), "{context}: line {line}");
                }
                assert!(!new.iter().any(|c| c.0 == ConstructKind::Link && c.1.contains('[')), "{context}: {new:?}");
            }
            assert_eq!(e.ids, ids, "{context}");
            assert_eq!(after.split('\n').count(), ids.len(), "{context}");
            for p in [Some(e.caret), e.anchor].into_iter().flatten() {
                assert!(p.line < e.lines.len() && p.col <= e.lines[p.line].chars().count(), "{context}: {p:?}");
            }
            assert_eq!(letters(&after), letters(&before), "{context}");
            assert_eq!(e.undo.len() > steps, after != before, "{context}");
            if after != before {
                e.undo();
                assert_eq!(e.text(), before, "{context}");
                e.redo();
                assert_eq!(e.text(), after, "{context}");
            }
        }
    }
}

#[test]
fn random_marks_on_plain_text_come_off_again() {
    for seed in 0..600u64 {
        let mut rng = Rng((seed * 0x9E37_79B9) | 1);
        let mut e = Editor::new(&note(&mut rng, false));
        for _ in 0..8 {
            aim(&mut e, &mut rng);
            let key = rng.pick(&[Key::B, Key::I]);
            let before = e.text();
            let context = format!("seed {seed}: {key:?} on {:?}", marked(&e));
            e.key(key, CTRL);
            e.key(key, CTRL);
            assert_eq!(e.text(), before, "{context}");
        }
    }
}
