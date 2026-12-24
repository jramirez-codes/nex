//! Random formatting over random notes.

use egui::Key;

use super::super::super::{CTRL, rules::Rng};
use super::marked;
use crate::project_notes::editor::Editor;
use crate::project_notes::editor::model::inline::{Construct, ConstructKind};
use crate::project_notes::editor::model::marking::line_constructs;
use crate::project_notes::editor::model::{self, Pos};

/// A construct's kind, shown text, and a link's address or a code's content.
type Construct3 = (ConstructKind, String, String);

/// Words with nothing that is inline syntax.
const WORDS: [&str; 9] = ["one", "two", "über", "don't", "a_b", "x", ".", "->", "2"];
/// Words that are some.
const SYNTAX: [&str; 21] = [
    "https://a.example/b_c",
    "https://a.example/_n_/x",
    "**1. x**",
    "**x:**",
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
    "[1]",
    "**a *b* c**",
    "*d **e** f*",
    "__two `o` x__",
    "[see **this**](u)",
    "~~**x** y~~",
];
/// What a random line starts with.
const STARTS: [&str; 9] = ["", "", "# ", "- ", "- [ ] ", "- [x] ", "> ", "- [ ]", "* "];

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

/// Each line's constructs: kind, shown text, and a link's address or a code's content.
fn reads(e: &Editor) -> Vec<Vec<Construct3>> {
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

/// Pressing `key` over and over from here doesn't pile markers up. (The first presses may still
/// settle on other markers, where stray ones are about.)
fn pressing_on_never_grows(e: &Editor, key: Key, context: &str) {
    let mut again = Editor::new(&e.text());
    (again.caret, again.anchor) = (e.caret, e.anchor);
    let states: Vec<String> = (0..8)
        .map(|_| {
            again.key(key, CTRL);
            marked(&again)
        })
        .collect();
    let lengths: Vec<usize> = states.iter().map(|s| s.chars().count()).collect();
    assert!(lengths[4..].iter().max() <= lengths[..4].iter().max(), "{context}: {states:#?}");
}

const URL: &str = "http://new.example";

/// The text without the markers a mark may add or take, ticks aside.
fn letters(text: &str) -> String {
    let unticked = |l: &str| match l.strip_prefix("- [x]") {
        Some(rest) if rest.is_empty() || rest.starts_with(' ') => format!("- [ ]{rest}"),
        _ => l.to_string(),
    };
    text.split('\n').map(unticked).collect::<Vec<_>>().join("\n").replace(['*', '_'], "")
}

/// Whether `new` is `old` with one `[` and, later, one `]()` put in, markers aside.
fn a_link_put_in(old: &str, new: &str) -> bool {
    let (old, new) = (old.replace(['*', '_'], ""), new.replace(['*', '_'], ""));
    new.match_indices('[').any(|(i, _)| {
        let rest = format!("{}{}", &new[..i], &new[i + 1..]);
        rest.match_indices("]()").any(|(j, _)| j >= i && format!("{}{}", &rest[..j], &rest[j + 3..]) == old)
    })
}

/// Whether all of `old` is still in `new`, in order.
fn nothing_lost(old: &str, new: &str) -> bool {
    let mut left = new.chars();
    old.chars().all(|c| left.any(|n| n == c))
}

/// The kind a line reads as with a letter typed at `col`.
fn typed_kind(line: &str, col: usize) -> model::LineKind {
    let mut chars: Vec<char> = line.chars().collect();
    chars.insert(col.min(chars.len()), 'x');
    model::classify(&[chars.into_iter().collect()])[0]
}

/// Whether a URL pasted over the selection may replace it.
fn may_be_replaced(e: &Editor) -> bool {
    let Some(anchor) = e.anchor.filter(|a| *a != e.caret) else { return true };
    let (a, b) = (anchor.min(e.caret), anchor.max(e.caret));
    let kind = model::classify(&e.lines)[a.line];
    if a.line != b.line || kind.is_code_block() {
        return true;
    }
    let line = &e.lines[a.line];
    let marker = model::marker_len(line, kind).min(line.chars().count());
    let selected: String = line.chars().take(b.col).skip(a.col.max(marker)).collect();
    let address = line_constructs(line, marker).iter().any(|c| c.kind == ConstructKind::Link && c.content.end + 2 <= a.col && b.col < c.all.end);
    selected.trim().is_empty() || selected.trim().starts_with("http") || address
}

/// When the press put an empty pair in at the caret, or took one out: the text before and
/// after it with a letter typed there.
fn typed_in_pair(before: &str, e: &Editor) -> Option<(Editor, Editor)> {
    let with = |lines: &[String], col: usize| {
        let mut lines = lines.to_vec();
        let mut chars: Vec<char> = lines[e.caret.line].chars().collect();
        chars.insert(col, 'x');
        lines[e.caret.line] = chars.into_iter().collect();
        Editor::new(&lines.join("\n"))
    };
    // Whether `long` is `short` with `pair` at `at`.
    let holds = |long: &str, short: &str, at: usize, pair: &str| {
        let mut chars: Vec<char> = short.chars().collect();
        at <= chars.len() && {
            chars.splice(at..at, pair.chars());
            chars.into_iter().eq(long.chars())
        }
    };
    let old = Editor::new(before);
    let (was, is) = (&old.lines[e.caret.line], &e.lines[e.caret.line]);
    [("**", "**"), ("*", "*"), ("[", "]()")].into_iter().find_map(|(open, close)| {
        let pair = format!("{open}{close}");
        let put_in = e.caret.col.checked_sub(open.len()).filter(|&at| holds(is, was, at, &pair));
        if let Some(at) = put_in {
            return Some((with(&old.lines, at), with(&e.lines, e.caret.col)));
        }
        let taken_out = holds(was, is, e.caret.col, &pair);
        taken_out.then(|| (with(&old.lines, e.caret.col + open.len()), with(&e.lines, e.caret.col)))
    })
}

#[test]
fn random_formatting_keeps_the_text_and_undoes() {
    for seed in 0..1500u64 {
        let mut rng = Rng((seed * 0x9E37_79B9) | 1);
        let mut e = Editor::new(&note(&mut rng, true));
        for _ in 0..12 {
            aim(&mut e, &mut rng);
            // `None` is a URL pasted.
            let key = rng.pick(&[Some(Key::B), Some(Key::I), Some(Key::K), Some(Key::Enter), None]);
            let (before, ids, steps) = (e.text(), e.ids.clone(), e.undo.len());
            let context = format!("seed {seed}: {key:?} on {:?}", marked(&e));
            let (read, kinds, caret) = (reads(&e), model::classify(&e.lines), e.caret);
            let (replaceable, selected) = (may_be_replaced(&e), e.anchor.is_some_and(|a| a != e.caret));
            // White space alone selected is nothing selected, to Ctrl+K.
            let blank = e.anchor.is_none_or(|a| {
                let (from, to) = (a.min(caret), a.max(caret));
                from.line == to.line && e.lines[to.line].chars().take(to.col).skip(from.col).all(char::is_whitespace)
            });
            let old_line = e.lines[caret.line].clone();
            let mark = match key {
                Some(Key::B) => Some(ConstructKind::Bold),
                Some(Key::I) => Some(ConstructKind::Italic),
                _ => None,
            };
            if let Some(key) = key.filter(|_| mark.is_some()) {
                pressing_on_never_grows(&e, key, &context);
            }
            match key {
                Some(key) => drop(e.key(key, CTRL)),
                None => e.paste(URL),
            }
            let after = e.text();
            // A plain paste is the editor's own, and may join lines.
            if key.is_none() && replaceable {
                if after != before {
                    e.undo();
                    assert_eq!(e.text(), before, "{context}");
                    e.redo();
                }
                continue;
            }
            assert_eq!(e.ids, ids, "{context}");
            assert_eq!(after.split('\n').count(), ids.len(), "{context}");
            for p in [Some(e.caret), e.anchor].into_iter().flatten() {
                assert!(p.line < e.lines.len() && p.col <= e.lines[p.line].chars().count(), "{context}: {p:?}");
            }
            assert_eq!(e.undo.len() > steps, after != before, "{context}");
            match key {
                None => assert!(nothing_lost(&before, &after), "{context}: {after:?}"),
                Some(Key::K) => assert!(after == before || a_link_put_in(&before, &after), "{context}: {after:?}"),
                _ => assert_eq!(letters(&after), letters(&before), "{context}"),
            }
            if mark.is_some() || key == Some(Key::K) || key.is_none() {
                let (mut read, mut now) = (read, reads(&e));
                // An empty pair is judged with a letter typed in it: bare, its stars can
                // pair with later ones until one is.
                if blank && let Some((typed_old, typed_new)) = typed_in_pair(&before, &e) {
                    (read, now) = (reads(&typed_old), reads(&typed_new));
                    // Beside a pair, a stray star is text or marker by what else stands there.
                    read.iter_mut().chain(&mut now).flatten().for_each(|c| c.1 = c.1.replace('*', ""));
                }
                for (line, (old, new)) in read.iter().zip(now).enumerate() {
                    let others = |r: &[Construct3]| r.iter().filter(|c| Some(c.0) != mark).cloned().collect::<Vec<_>>();
                    let (old, mut new) = (others(old), others(&new));
                    // A link's press makes one more of them, and no other difference.
                    if mark.is_none() && new.len() == old.len() + 1 {
                        let made = (0..new.len()).find(|&i| new[i].0 == ConstructKind::Link && old.get(i) != Some(&new[i]));
                        new.remove(made.unwrap_or_else(|| panic!("{context}: line {line}: {new:?}")));
                    }
                    assert_eq!(old, new, "{context}: line {line}");
                }
                // No line changes what it is, an empty pair judged with a letter in it. (What a
                // mark came off may start like a list item.)
                let came_off = mark.is_some() && after.len() < before.len();
                for (line, (old, new)) in kinds.iter().zip(model::classify(&e.lines)).enumerate() {
                    if *old != new && !came_off {
                        let was = match old {
                            model::LineKind::Blank | model::LineKind::Rule => typed_kind(&old_line, caret.col),
                            kind => *kind,
                        };
                        assert!(!selected && line == caret.line, "{context}: {after:?}");
                        assert_eq!(typed_kind(&e.lines[line], e.caret.col), was, "{context}: {after:?}");
                    }
                }
            }
            // An empty pair put in comes out with the next press.
            if let Some(key) = key.filter(|_| mark.is_some() && !selected && after.chars().count() > before.chars().count()) {
                if typed_in_pair(&before, &e).is_some() {
                    e.key(key, CTRL);
                    assert_eq!(e.text(), before, "{context}: the second press");
                    e.undo();
                    assert_eq!(e.text(), after, "{context}");
                }
            }
            if after != before {
                e.undo();
                assert_eq!(e.text(), before, "{context}");
                e.redo();
                assert_eq!(e.text(), after, "{context}");
            }
        }
    }
}

/// The shown letters of a line, and whether each has `kind`.
fn letters_marked(line: &str, kind: ConstructKind) -> Vec<(char, bool)> {
    let found = line_constructs(line, 0);
    let marker = |i: usize| found.iter().any(|c| c.all.contains(&i) && !c.content.contains(&i));
    let has = |i: usize| found.iter().any(|c| c.kind == kind && c.content.contains(&i));
    line.chars().enumerate().filter(|(i, c)| !marker(*i) && !c.is_whitespace()).map(|(i, c)| (c, has(i))).collect()
}

/// One marked run over plain words and other constructs: selecting in one of them takes the
/// mark off that one only.
#[test]
fn random_parts_of_a_span_come_off_alone() {
    const INSIDE: [&str; 5] = ["one", "two", "`code`", "~~gone~~", "[t](u)"];
    for seed in 0..600u64 {
        let mut rng = Rng((seed * 0x9E37_79B9) | 1);
        let (key, m, kind) = rng.pick(&[(Key::B, "**", ConstructKind::Bold), (Key::I, "*", ConstructKind::Italic)]);
        let nested = if key == Key::B { "*it al*" } else { "**bo ld**" };
        let words: Vec<&str> = (0..2 + rng.below(4)).map(|_| if rng.below(4) == 0 { nested } else { rng.pick(&INSIDE) }).collect();
        let line = format!("{m}{}{m}", words.join(" "));
        // Stars against stars don't always read as one run.
        if letters_marked(&line, kind).iter().any(|l| !l.1) {
            continue;
        }
        let at = rng.below(words.len());
        let start = m.len() + words[..at].iter().map(|w| w.chars().count() + 1).sum::<usize>();
        // Somewhere inside a construct, so the cut has to move out to its ends.
        let inside = words[at].chars().take_while(|c| "`~[*".contains(*c)).count();
        let len = if inside > 0 { 1 } else { words[at].chars().count() };
        let mut e = Editor::new(&line);
        (e.anchor, e.caret) = (Some(Pos::new(0, start + inside)), Pos::new(0, start + inside + len));
        let context = format!("seed {seed}: {key:?} on {:?}", marked(&e));
        e.key(key, CTRL);
        let after = e.text();
        let shown: Vec<usize> = words.iter().map(|w| letters_marked(w, kind).len()).collect();
        let from: usize = shown[..at].iter().sum();
        let now = letters_marked(&after, kind);
        for (i, (c, has)) in now.iter().enumerate() {
            if !(from..from + shown[at]).contains(&i) {
                assert!(has, "{context}: {c:?} lost it in {after:?}");
            }
        }
        assert!(now[from..from + shown[at]].iter().any(|l| !l.1), "{context}: nothing came off in {after:?}");
    }
}

/// A whole line selected: pressing again never leaves the mark on every letter still.
#[test]
fn random_selections_with_markers_in_them_toggle_back() {
    for seed in 0..600u64 {
        let mut rng = Rng((seed * 0x9E37_79B9) | 1);
        let (key, kind) = rng.pick(&[(Key::B, ConstructKind::Bold), (Key::I, ConstructKind::Italic)]);
        let words: Vec<&str> = (0..1 + rng.below(3)).map(|_| rng.pick(&["one", "**bold**", "*it*", "***both***"])).collect();
        let line = words.join(" ");
        let mut e = Editor::new(&line);
        (e.anchor, e.caret) = (Some(Pos::new(0, 0)), Pos::new(0, line.chars().count()));
        let all = |e: &Editor| letters_marked(&e.text(), kind).iter().all(|l| l.1);
        for _ in 0..3 {
            let was = all(&e);
            let context = format!("seed {seed}: {key:?} on {:?}", marked(&e));
            e.key(key, CTRL);
            assert_eq!(all(&e), !was && all(&e), "{context}: {:?}", e.text());
        }
    }
}

/// Between two words of a marked run, the other mark and a link go in as an empty pair.
#[test]
fn random_empty_pairs_go_into_spans() {
    for seed in 0..200u64 {
        let mut rng = Rng((seed * 0x9E37_79B9) | 1);
        let (m, key) = rng.pick(&[("**", Key::I), ("*", Key::B), ("**", Key::K), ("*", Key::K)]);
        let start = rng.pick(&STARTS[..6]);
        let line = format!("{start}{m}one  two{m}");
        let col = start.chars().count() + m.len() + 4;
        let mut e = Editor::new(&line);
        e.set_caret(0, col);
        let context = format!("seed {seed}: {key:?} on {:?}", marked(&e));
        e.key(key, CTRL);
        assert_ne!(e.text(), line, "{context}");
        if key != Key::K {
            e.key(key, CTRL);
            assert_eq!(e.text(), line, "{context}");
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
