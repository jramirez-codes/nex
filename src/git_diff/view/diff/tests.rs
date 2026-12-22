//! Tests of the diff column's line jobs and their cache.

use egui::text::LayoutJob;
use egui::{Color32, FontId};

use super::LineCache;
use super::lines::{CachedLine, brighten, code_job};
use crate::git_diff::git::diff::{FileDiff, Hunk, Line, LineKind};
use crate::git_diff::syntax::Token;
use crate::git_diff::view::mono;
use crate::ui::theme::Theme;

fn theme() -> Theme {
    let k = |v: u8| Color32::from_rgb(v, v, v);
    Theme {
        window: k(0),
        card: k(10),
        text: k(200),
        text_bright: k(250),
        text_dim: k(120),
        green: k(1),
        red: k(2),
        yellow: k(3),
        blue: k(4),
        magenta: k(5),
        cyan: k(6),
        accent: k(7),
        selection: k(8),
        selection_text: None,
    }
}

#[test]
fn code_job_merges_tokens_and_emphasis() {
    // "let é = 1;": keyword "let", changed word "é = 1" crossing into the number.
    let text = "let é = 1;".to_string();
    let one = text.find('1').unwrap();
    let line = Line {
        kind: LineKind::Added,
        old_no: None,
        new_no: Some(1),
        emphasis: std::iter::once(4..one + 1).collect(),
        syntax: vec![(0..3, Token::Keyword), (one..one + 1, Token::Number)],
        text,
        no_newline: false,
    };
    let c = theme();
    let job = code_job(&line, &mono(12.0), &c, Some(c.green), false);
    let parts: Vec<(&str, Color32, bool)> =
        job.sections.iter().map(|s| (&job.text[s.byte_range.clone()], s.format.color, s.format.background != Color32::TRANSPARENT)).collect();
    assert_eq!(
        parts,
        vec![
            ("let", c.magenta, false),
            (" ", c.text, false),
            ("é = ", brighten(c.text), true),
            ("1", brighten(c.yellow), true),
            (";", c.text, false),
        ]
    );
}

fn plain_line(text: &str) -> Line {
    Line {
        kind: LineKind::Context,
        old_no: Some(1),
        new_no: Some(1),
        text: text.to_string(),
        emphasis: Vec::new(),
        syntax: Vec::new(),
        no_newline: false,
    }
}

fn one_hunk(lines: Vec<Line>) -> FileDiff {
    let n = lines.len() as u32;
    let hunk = Hunk { old_start: 1, old_len: n, new_start: 1, new_len: n, context: String::new(), lines, colored: false };
    FileDiff { hunks: vec![hunk], ..Default::default() }
}

fn first_color(l: &CachedLine) -> Color32 {
    l.job.sections[0].format.color
}

#[test]
fn line_cache_keeps_jobs_until_colors_arrive() {
    let d = one_hunk(vec![plain_line("let a = 1;"), plain_line("let b = 2;")]);
    let (c, font) = (theme(), mono(12.0));
    let mut cache = LineCache::default();
    cache.sync(1, &d, 12.0, &c);
    assert_eq!(first_color(cache.line(0, 0, &d.hunks[0].lines[0], &font, &c)), c.text);

    let mut colored = d.hunks[0].lines[0].clone();
    colored.syntax = vec![(0..3, Token::Keyword)];
    let built = cache.line(0, 0, &colored, &font, &c);
    assert_eq!(first_color(built), c.magenta);
    let sections = built.job.sections.clone();
    assert_eq!(cache.line(0, 0, &colored, &font, &c).job.sections, sections);

    // As many tokens, but another one: rebuilt too.
    colored.syntax = vec![(0..3, Token::String)];
    assert_eq!(first_color(cache.line(0, 0, &colored, &font, &c)), c.green);
}

#[test]
fn line_cache_resets_for_another_diff_size_or_theme() {
    let d = one_hunk(vec![Line { kind: LineKind::Added, ..plain_line("let a = 1;") }]);
    let (c, font) = (theme(), mono(12.0));
    let line = &d.hunks[0].lines[0];
    let mut cache = LineCache::default();
    let fill = |cache: &mut LineCache| {
        cache.sync(1, &d, 12.0, &c);
        cache.line(0, 0, line, &font, &c);
    };

    fill(&mut cache);
    cache.sync(1, &d, 12.0, &theme());
    assert!(cache.hunks[0][0].is_some());

    cache.sync(2, &d, 12.0, &c);
    assert!(cache.hunks[0][0].is_none());

    fill(&mut cache);
    cache.sync(1, &d, 14.0, &c);
    assert!(cache.hunks[0][0].is_none());
    assert_eq!(cache.line(0, 0, line, &mono(14.0), &c).job.sections[0].format.font_id, mono(14.0));

    fill(&mut cache);
    let other = Theme { green: Color32::from_rgb(9, 9, 9), ..theme() };
    let before = cache.line(0, 0, line, &font, &c).job.sections[0].format.clone();
    cache.sync(1, &d, 12.0, &other);
    assert!(cache.hunks[0][0].is_none());
    let mut with_emphasis = line.clone();
    with_emphasis.emphasis = std::iter::once(0..3).collect();
    let background = cache.line(0, 0, &with_emphasis, &font, &other).job.sections[0].format.background;
    assert_eq!(background, other.green.gamma_multiply(0.32));
    assert_eq!(before.color, c.text);

    // As a guard, another number of hunks resets it too.
    fill(&mut cache);
    cache.sync(1, &FileDiff::default(), 12.0, &c);
    assert!(cache.hunks.is_empty());
}

#[test]
fn line_numbers_are_kept_as_strings() {
    let d = one_hunk(vec![Line { old_no: Some(12), new_no: None, ..plain_line("x") }]);
    let c = theme();
    let mut cache = LineCache::default();
    cache.sync(1, &d, 12.0, &c);
    let l = cache.line(0, 0, &d.hunks[0].lines[0], &mono(12.0), &c);
    assert_eq!((l.old_no.as_deref(), l.new_no.as_deref()), (Some("12"), None));
}

/// A frame's work for 60 lines on screen, built anew against kept in the cache:
/// `cargo test --release diff_lines_measure -- --ignored --nocapture`
#[test]
#[ignore]
fn diff_lines_measure() {
    use std::hint::black_box;
    use std::time::Instant;

    let lines: Vec<Line> = (0..60u32)
        .map(|i| {
            let text = format!("    let total_{i:02} = items.iter().map(|item| item.size).sum::<usize>() + {i:02};");
            let at = |part: &str| {
                let a = text.find(part).unwrap();
                a..a + part.len()
            };
            let syntax = vec![
                (at("let"), Token::Keyword),
                (at("iter"), Token::Function),
                (at("map"), Token::Function),
                (at("sum"), Token::Function),
                (at("usize"), Token::Type),
            ];
            let emphasis = std::iter::once(at("item.size")).collect();
            Line { kind: LineKind::Added, old_no: Some(1000 + i), new_no: Some(1000 + i), syntax, emphasis, ..plain_line(&text) }
        })
        .collect();
    let d = one_hunk(lines);
    let lines = &d.hunks[0].lines;
    // egui's own font: the app's aren't installed in a bare context.
    let (c, font) = (theme(), FontId::monospace(13.0));
    let mut cache = LineCache::default();
    cache.sync(1, &d, 13.0, &c);

    // What every frame did for each line before the cache.
    let old = |line: &Line| {
        black_box((line.old_no.map(|n| n.to_string()), line.new_no.map(|n| n.to_string())));
        code_job(line, &font, &c, Some(c.green), false)
    };
    let mut new = |k: usize| {
        let cached = cache.line(0, k, &lines[k], &font, &c);
        black_box((&cached.old_no, &cached.new_no));
        cached.job.clone()
    };
    for (k, line) in lines.iter().enumerate() {
        assert_eq!(new(k), old(line));
    }

    const FRAMES: u32 = 2000;
    let time = |frame: &mut dyn FnMut()| {
        let start = Instant::now();
        for _ in 0..FRAMES {
            frame();
        }
        start.elapsed().as_secs_f64() * 1e6 / f64::from(FRAMES)
    };
    let old_us = time(&mut || lines.iter().for_each(|line| drop(black_box(old(line)))));
    let new_us = time(&mut || (0..lines.len()).for_each(|k| drop(black_box(new(k)))));
    println!("jobs and numbers, per frame of 60 lines: old {old_us:.1} µs, new {new_us:.1} µs");

    // With egui's layout of each job (cached by egui after the first frame).
    let ctx = egui::Context::default();
    let full = |job: &mut dyn FnMut(usize) -> LayoutJob| {
        let mut total = 0.0;
        for _ in 0..FRAMES {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                let start = Instant::now();
                for k in 0..lines.len() {
                    let job = job(k);
                    black_box(ctx.fonts_mut(|f| f.layout_job(job)));
                }
                total += start.elapsed().as_secs_f64() * 1e6;
            });
        }
        total / f64::from(FRAMES)
    };
    let old_us = full(&mut |k| old(&lines[k]));
    let new_us = full(&mut |k| new(k));
    println!("with layout_job, per frame of 60 lines: old {old_us:.1} µs, new {new_us:.1} µs");
}
