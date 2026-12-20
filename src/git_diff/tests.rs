//! Loading a real (temporary) repository, and syntax colors. The parsers' tests sit next to
//! them in `git/`.

use std::path::{Path, PathBuf};
use std::process::Command;

use egui::{Key, Modifiers};

use crate::git_diff::git::diff::{FileDiff, LineKind, load_diff, parse_diff};
use crate::git_diff::git::status::{Change, FileChange, Snapshot, Status, load_status};
use crate::git_diff::syntax::Token;

/// A fresh repository in the temp folder, with one commit of `a.txt`.
fn repo(name: &str) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join(format!("nex-diff-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=nex", "-c", "user.email=nex@example.com", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
    };
    // No git on this machine: nothing to test against.
    git(&["init", "-q", "-b", "main"]).ok().filter(|o| o.status.success())?;
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    std::fs::write(dir.join("gone.txt"), "bye\n").unwrap();
    git(&["add", "."]).unwrap();
    git(&["commit", "-q", "-m", "first"]).unwrap();
    Some(dir)
}

fn sh(dir: &Path, args: &[&str]) {
    Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
}

#[test]
fn loads_a_real_repository() {
    let Some(dir) = repo("real") else { return };
    std::fs::write(dir.join("a.txt"), "one\n2\nthree\nfour\n").unwrap();
    std::fs::write(dir.join("staged.txt"), "s1\ns2\n").unwrap();
    sh(&dir, &["add", "staged.txt"]);
    std::fs::remove_file(dir.join("gone.txt")).unwrap();
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/new.txt"), "x\ny\nz").unwrap();

    // From a subfolder too: the whole repository is shown.
    let Status::Ready(s) = load_status(&dir.join("sub")) else { panic!("not loaded") };
    assert_eq!(s.branch, "main");
    assert_eq!(s.root.canonicalize().unwrap(), dir.canonicalize().unwrap());
    let staged: Vec<_> = s.staged.iter().map(|f| (f.path.as_str(), f.change, f.counts)).collect();
    assert_eq!(staged, vec![("staged.txt", Change::Added, Some((2, 0)))]);
    let unstaged: Vec<_> = s.unstaged.iter().map(|f| (f.path.as_str(), f.change, f.counts)).collect();
    assert_eq!(
        unstaged,
        vec![
            ("a.txt", Change::Modified, Some((2, 1))),
            ("gone.txt", Change::Deleted, Some((0, 1))),
            ("sub/new.txt", Change::Untracked, Some((3, 0)))
        ]
    );

    let d = load_diff(&s.root, &s.unstaged[0]).unwrap();
    assert_eq!(d.hunks.len(), 1);
    let added: Vec<&str> = d.hunks[0].lines.iter().filter(|l| l.kind == LineKind::Added).map(|l| l.text.as_str()).collect();
    assert_eq!(added, vec!["2", "four"]);

    let d = load_diff(&s.root, &s.unstaged[2]).unwrap();
    let lines: Vec<&str> = d.hunks[0].lines.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(lines, vec!["x", "y", "z"]);
    assert!(d.hunks[0].lines[2].no_newline);

    let d = load_diff(&s.root, &s.staged[0]).unwrap();
    assert_eq!(d.hunks[0].lines.len(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn folders_outside_a_repository() {
    let dir = std::env::temp_dir().join(format!("nex-diff-{}-plain", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // The temp folder itself could sit inside a repository on some machines; only check
    // what can be known.
    match load_status(&dir) {
        Status::NotRepo | Status::NoGit | Status::Ready(_) => {}
        Status::Failed(e) => panic!("{e}"),
        Status::NeedsLogin => panic!("a local folder needs no login"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A one-hunk diff of `lines` (each with its `+`/`-`/` ` prefix), colored as `path`.
fn highlighted(path: &str, lines: &[&str]) -> FileDiff {
    let old = lines.iter().filter(|l| !l.starts_with('+')).count();
    let new = lines.iter().filter(|l| !l.starts_with('-')).count();
    let mut out = format!("@@ -1,{old} +1,{new} @@\n");
    for l in lines {
        out.push_str(l);
        out.push('\n');
    }
    let mut d = parse_diff(&out);
    super::syntax::highlight_file(&mut d, path, None);
    d
}

/// The token covering the first occurrence of `needle` in line `i`.
fn token_at(d: &FileDiff, i: usize, needle: &str) -> Option<Token> {
    let line = &d.hunks[0].lines[i];
    let at = line.text.find(needle).expect("needle in line");
    line.syntax.iter().find(|(r, _)| r.start <= at && at < r.end).map(|(_, t)| *t)
}

#[test]
fn syntax_rust_tokens() {
    let d = highlighted("src/main.rs", &[" fn main() {", "+    let s = \"hi\"; // note", "+    let n = 42;", " }"]);
    assert_eq!(token_at(&d, 0, "fn"), Some(Token::Keyword));
    assert_eq!(token_at(&d, 0, "main"), Some(Token::Function));
    assert_eq!(token_at(&d, 1, "hi"), Some(Token::String));
    assert_eq!(token_at(&d, 1, "note"), Some(Token::Comment));
    assert_eq!(token_at(&d, 2, "42"), Some(Token::Number));
}

#[test]
fn syntax_block_comment_spans_lines() {
    let d = highlighted("a.c", &[" /* start", "+   still a comment", "+*/", "+int x;"]);
    assert_eq!(token_at(&d, 1, "still"), Some(Token::Comment));
    assert_ne!(token_at(&d, 3, "int"), Some(Token::Comment));
}

#[test]
fn syntax_old_and_new_sides_are_separate() {
    // The removed line opens a string; the added line after it must not be inside it.
    let d = highlighted("a.py", &["-x = \"\"\"open", "+y = 1"]);
    assert_eq!(token_at(&d, 0, "open"), Some(Token::String));
    assert_eq!(token_at(&d, 1, "1"), Some(Token::Number));
}

#[test]
fn syntax_detection() {
    use super::syntax::syntax_for;
    assert!(syntax_for("notes.xyz", None).is_none());
    assert!(syntax_for("README", None).is_none());
    assert_eq!(syntax_for("Cargo.toml", None).map(|s| s.name.as_str()), Some("TOML"));
    assert!(syntax_for("web/app.tsx", None).is_some());
    assert!(syntax_for("Dockerfile", None).is_some());
    assert!(syntax_for("bin/run", Some("#!/bin/bash")).is_some());
    let d = highlighted("notes.xyz", &["+fn main() {}"]);
    assert!(d.hunks[0].lines[0].syntax.is_empty());
}

#[test]
fn syntax_reuses_unchanged_hunks() {
    let first = "@@ -1,1 +1,1 @@\n-let a = 1;\n+let a = 2;\n@@ -9,1 +9,1 @@\n-let b = 1;\n+let b = 2;\n";
    let mut prev = parse_diff(first);
    super::syntax::highlight_file(&mut prev, "x.rs", None);
    // Pretend the first hunk was colored differently last time: it must be copied, not re-read.
    prev.hunks[0].lines[0].syntax = vec![(0..3, Token::Comment)];
    let second = first.replace("let b = 2", "let b = 3");
    let mut next = parse_diff(&second);
    super::syntax::highlight_file(&mut next, "x.rs", Some(&prev));
    assert!(next.hunks.iter().all(|h| h.colored));
    assert_eq!(next.hunks[0].lines[0].syntax, vec![(0..3, Token::Comment)]);
    let line = &next.hunks[1].lines[1];
    assert!(line.syntax.iter().any(|(r, t)| *t == Token::Number && &line.text[r.clone()] == "3"));
    // A plain (not yet colored) previous diff is never copied from.
    let plain = parse_diff(first);
    let mut again = parse_diff(first);
    super::syntax::highlight_file(&mut again, "x.rs", Some(&plain));
    assert_eq!(token_at(&again, 0, "let"), Some(Token::Keyword));
}

#[test]
fn syntax_colorer_resumes_mid_hunk() {
    // One line per step: the parser state must carry over from one step to the next.
    let mut d = parse_diff("@@ -1,3 +1,4 @@\n /* start\n+   still a comment\n+*/\n+int x = 1;\n");
    let mut c = super::syntax::Colorer::new(&d, "a.c").unwrap();
    for i in 0..4 {
        assert!(!d.hunks[0].colored);
        assert_eq!(c.step(&mut d, 0, 1), i..i + 1);
    }
    assert!(d.hunks[0].colored);
    assert_eq!(c.step(&mut d, 0, 1), 0..0, "a colored hunk has nothing left");
    assert_eq!(token_at(&d, 1, "still"), Some(Token::Comment));
    assert_eq!(token_at(&d, 3, "1"), Some(Token::Number));
}

#[test]
fn syntax_colors_from_the_view_down_first() {
    let mut d = parse_diff("@@ -1,1 +1,1 @@\n+a\n@@ -5,1 +5,1 @@\n+b\n@@ -9,1 +9,1 @@\n+c\n@@ -13,1 +13,1 @@\n+d\n");
    let next = super::syntax::next;
    assert_eq!(next(&d, 2), Some(2));
    d.hunks[2].colored = true;
    assert_eq!(next(&d, 2), Some(3), "then the hunks below the view");
    d.hunks[3].colored = true;
    assert_eq!(next(&d, 2), Some(0), "then those above it");
    assert_eq!(next(&d, 99), Some(0), "a focus past the end is clamped");
    d.hunks[0].colored = true;
    d.hunks[1].colored = true;
    assert_eq!(next(&d, 2), None);
}

#[test]
fn big_diffs_show_first_and_color_in_chunks() {
    let Some(dir) = repo("stream") else { return };
    // Big enough that coloring it takes well over the first-paint budget.
    let body: String = (0..800).map(|i| format!("fn f{i}() -> u32 {{ \"s\".len() as u32 + {i} }} // c\n")).collect();
    std::fs::write(dir.join("big.rs"), body).unwrap();
    let ctx = egui::Context::default();
    let mut g = super::GitDiff::new(&ctx, dir.clone());
    let start = std::time::Instant::now();
    let mut saw_partial = false;
    loop {
        assert!(start.elapsed() < std::time::Duration::from_secs(60), "the diff never finished coloring");
        g.poll();
        if let Some((_, d)) = &g.diff
            && let Ok(d) = d.as_ref()
        {
            let colored = d.hunks[0].lines.iter().filter(|l| !l.syntax.is_empty()).count();
            saw_partial |= colored < d.hunks[0].lines.len();
            if !g.diff_job.running() && d.hunks.iter().all(|h| h.colored) {
                let last = d.hunks[0].lines.last().unwrap();
                assert!(last.syntax.iter().any(|(_, t)| *t == Token::Comment));
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(saw_partial, "the diff showed before it was fully colored");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A pane on a folder of its own, for keys: nothing has to load.
fn pane() -> super::GitDiff {
    super::GitDiff::new(&egui::Context::default(), std::env::temp_dir())
}

#[test]
fn keys_scroll_the_diff_and_move_the_list() {
    let mut g = pane();
    g.focus = super::Column::Diff;
    let step = g.view.line_height * 3.0;
    for (n, key) in [Key::ArrowDown, Key::J].into_iter().enumerate() {
        assert!(g.key(key, Modifiers::NONE));
        assert_eq!(g.diff_scroll.target, step * (n + 1) as f32);
    }
    assert!(g.key(Key::End, Modifiers::NONE));
    assert_eq!(g.diff_scroll.target, f32::MAX);
    assert!(g.key(Key::Home, Modifiers::NONE));
    assert_eq!(g.diff_scroll.target, 0.0);
    for mods in [Modifiers::CTRL, Modifiers::ALT] {
        for key in [Key::ArrowDown, Key::J, Key::End] {
            assert!(!g.key(key, mods));
        }
    }
    assert_eq!(g.diff_scroll.target, 0.0);

    // On the list the same keys pick files.
    let file = |path: &str| FileChange { path: path.into(), orig: None, change: Change::Modified, staged: false, counts: None };
    let files = vec![file("a.txt"), file("b.txt")];
    let snap = Snapshot { root: std::env::temp_dir(), branch: "main".into(), ahead: 0, behind: 0, staged: Vec::new(), unstaged: files };
    g.set_status(Status::Ready(snap));
    g.focus = super::Column::List;
    let path = |g: &super::GitDiff| g.selected.as_ref().map(|s| s.path.clone());
    assert_eq!(path(&g).as_deref(), Some("a.txt"));
    assert!(g.key(Key::ArrowDown, Modifiers::NONE));
    assert_eq!(path(&g).as_deref(), Some("b.txt"));
    assert!(g.key(Key::K, Modifiers::NONE));
    assert_eq!(path(&g).as_deref(), Some("a.txt"));
    assert_eq!(g.diff_scroll.target, 0.0);
}

#[test]
fn escape_goes_back_only_on_a_narrow_screen() {
    let mut g = pane();
    g.view.narrow = true;
    g.show_detail = true;
    assert!(g.key(Key::Escape, Modifiers::NONE));
    assert!(!g.show_detail);
    g.view.narrow = false;
    g.show_detail = true;
    assert!(!g.key(Key::Escape, Modifiers::NONE));
    assert!(g.show_detail);
}

#[test]
fn a_refused_login_here_asks_for_nothing() {
    let mut g = pane();
    g.set_status(Status::NeedsLogin);
    assert!(g.requests.is_empty());
}

fn append(path: &Path, text: &str) {
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(text.as_bytes()).unwrap();
}

/// Set `path`'s modified time `secs` seconds back: old enough to vouch for its contents (see `RACY`).
fn age(path: &Path, secs: u64) {
    let when = std::time::SystemTime::now() - std::time::Duration::from_secs(secs);
    std::fs::File::options().write(true).open(path).unwrap().set_modified(when).unwrap();
}

#[test]
fn unchanged_repository_is_one_status() {
    use crate::git_diff::git::status::{StatusCache, StatusLoad, load_status_cached};
    let Some(dir) = repo("unchanged") else { return };
    std::fs::write(dir.join("a.txt"), "one\n2\nthree\n").unwrap();
    std::fs::write(dir.join("new.txt"), "x\ny\n").unwrap();
    let cache = std::sync::Mutex::new(StatusCache::default());
    // Just written: too recent to vouch for, so no fingerprint (every read is a full one).
    assert!(matches!(load_status_cached(&dir, &cache, None), StatusLoad::Changed { status: Status::Ready(_), fingerprint: None }));
    age(&dir.join("a.txt"), 60);
    age(&dir.join("new.txt"), 60);

    let StatusLoad::Changed { status: Status::Ready(s), fingerprint: Some(fp) } = load_status_cached(&dir, &cache, None) else {
        panic!("not loaded")
    };
    assert_eq!(s.unstaged[0].counts, Some((1, 1)));
    assert_eq!(load_status_cached(&dir, &cache, Some(fp)), StatusLoad::Unchanged);

    // Same status output, but the file changed again: only the stat tells.
    append(&dir.join("a.txt"), "four\n");
    age(&dir.join("a.txt"), 30);
    let StatusLoad::Changed { status: Status::Ready(s), fingerprint: Some(fp2) } = load_status_cached(&dir, &cache, Some(fp)) else {
        panic!("edit not seen")
    };
    assert_ne!(fp, fp2);
    assert_eq!(s.unstaged[0].counts, Some((2, 1)));

    sh(&dir, &["add", "a.txt"]);
    let StatusLoad::Changed { fingerprint: Some(fp3), .. } = load_status_cached(&dir, &cache, Some(fp2)) else { panic!("add not seen") };
    assert_eq!(load_status_cached(&dir, &cache, Some(fp3)), StatusLoad::Unchanged);

    std::fs::write(dir.join("other.txt"), "o\n").unwrap();
    assert!(matches!(load_status_cached(&dir, &cache, Some(fp3)), StatusLoad::Changed { .. }));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn untracked_counts_are_cached_by_mtime_and_size() {
    use crate::git_diff::git::status::{StatusCache, count_untracked};
    let dir = std::env::temp_dir().join(format!("nex-diff-{}-counts", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("f.txt"), "a\nb\n").unwrap();
    age(&dir.join("f.txt"), 60);
    let cache = std::sync::Mutex::new(StatusCache::default());
    let calls = std::cell::Cell::new(0);
    let count = |p: &Path| {
        calls.set(calls.get() + 1);
        Some(std::fs::read_to_string(p).unwrap().lines().count() as u32)
    };
    assert_eq!(count_untracked(&cache, &dir, "f.txt", count), Some(2));
    assert_eq!(count_untracked(&cache, &dir, "f.txt", count), Some(2));
    assert_eq!(calls.get(), 1);
    std::fs::write(dir.join("f.txt"), "a\nb\nc\nd\n").unwrap();
    // Just written: counted every time until its modified time is old enough to vouch for it.
    assert_eq!(count_untracked(&cache, &dir, "f.txt", count), Some(4));
    assert_eq!(count_untracked(&cache, &dir, "f.txt", count), Some(4));
    assert_eq!(calls.get(), 3);
    age(&dir.join("f.txt"), 30);
    assert_eq!(count_untracked(&cache, &dir, "f.txt", count), Some(4));
    assert_eq!(count_untracked(&cache, &dir, "f.txt", count), Some(4));
    assert_eq!(calls.get(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cached_root_survives_until_the_repository_goes() {
    use crate::git_diff::git::status::{StatusCache, StatusLoad, load_status_cached};
    let Some(dir) = repo("rootgone") else { return };
    let cache = std::sync::Mutex::new(StatusCache::default());
    assert!(matches!(load_status_cached(&dir, &cache, None), StatusLoad::Changed { status: Status::Ready(_), .. }));
    std::fs::remove_dir_all(dir.join(".git")).unwrap();
    // Not a repository any more (unless the temp folder sits inside one): what `load_status` says.
    let expected = load_status(&dir);
    assert_eq!(load_status_cached(&dir, &cache, None), StatusLoad::Changed { status: expected, fingerprint: None });
    let _ = std::fs::remove_dir_all(&dir);
}

/// A listed submodule's own folder doesn't change when what's inside it does: no fingerprint then.
#[test]
fn a_listed_submodule_gives_no_fingerprint() {
    use crate::git_diff::git::status::{StatusCache, StatusLoad, load_status_cached};
    let Some(dir) = repo("gitlink") else { return };
    let sub = dir.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    sh(&sub, &["init", "-q"]);
    std::fs::write(sub.join("s.txt"), "s\n").unwrap();
    sh(&sub, &["add", "."]);
    sh(&sub, &["-c", "user.name=nex", "-c", "user.email=nex@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "-m", "s"]);
    sh(&dir, &["add", "sub"]);
    let cache = std::sync::Mutex::new(StatusCache::default());
    let StatusLoad::Changed { status: Status::Ready(s), fingerprint } = load_status_cached(&dir, &cache, None) else { panic!("not loaded") };
    assert!(s.staged.iter().any(|f| f.path == "sub"), "{s:?}");
    assert_eq!(fingerprint, None);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `git init` (or a submodule) in a subfolder after the root was found: the subfolder's own
/// repository is shown, not the one found before.
#[test]
fn cached_root_gives_way_to_a_nested_repository() {
    use crate::git_diff::git::status::{StatusCache, StatusLoad, load_status_cached};
    let Some(dir) = repo("nested") else { return };
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("sub/inner.txt"), "i\n").unwrap();
    let cache = std::sync::Mutex::new(StatusCache::default());
    let StatusLoad::Changed { status: Status::Ready(s), .. } = load_status_cached(&dir.join("sub"), &cache, None) else { panic!("not loaded") };
    assert_eq!(s.root.canonicalize().unwrap(), dir.canonicalize().unwrap());
    sh(&dir.join("sub"), &["init", "-q"]);
    let StatusLoad::Changed { status: Status::Ready(s), .. } = load_status_cached(&dir.join("sub"), &cache, None) else { panic!("not loaded") };
    assert_eq!(s.root.canonicalize().unwrap(), dir.join("sub").canonicalize().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A re-read diff that hashes the same but came colored gives its colors to the one shown.
#[test]
fn unchanged_diff_gives_its_colors() {
    let mut shown = parse_diff("@@ -1,2 +1,2 @@\n one\n-two\n+2\n");
    let mut new = shown.clone();
    new.hunks[0].colored = true;
    new.hunks[0].lines[1].syntax = vec![(0..1, Token::Keyword)];
    super::take_colors(&mut shown, new.clone());
    assert_eq!(shown, new);
    // Colors already there stay.
    let mut plain = new.clone();
    plain.hunks[0].colored = false;
    plain.hunks[0].lines[1].syntax.clear();
    super::take_colors(&mut shown, plain);
    assert_eq!(shown, new);
}

#[test]
fn content_hash_ignores_colors() {
    use crate::git_diff::git::diff::content_hash;
    let plain = parse_diff("@@ -1,2 +1,2 @@\n one\n-two\n+2\n");
    let mut colored = plain.clone();
    colored.hunks[0].colored = true;
    colored.hunks[0].lines[1].syntax = vec![(0..1, Token::Keyword)];
    assert_eq!(content_hash(&Ok(plain.clone())), content_hash(&Ok(colored)));
    let changed = parse_diff("@@ -1,2 +1,2 @@\n one\n-two\n+3\n");
    assert_ne!(content_hash(&Ok(plain.clone())), content_hash(&Ok(changed)));
    assert_ne!(content_hash(&Ok(plain)), content_hash(&Err("x".into())));
}

/// Poll the pane until `done`, up to 10 s.
fn settle(d: &mut super::GitDiff, done: impl Fn(&super::GitDiff) -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while std::time::Instant::now() < end {
        d.poll();
        if done(d) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("pane did not settle");
}

#[test]
fn timed_reread_of_an_unchanged_repo_sends_nothing() {
    use std::time::{Duration, Instant};
    let Some(dir) = repo("reread") else { return };
    std::fs::write(dir.join("a.txt"), "one\n2\nthree\n").unwrap();
    age(&dir.join("a.txt"), 60);
    let mut d = super::GitDiff::new(&egui::Context::default(), dir.clone());
    settle(&mut d, |d| !d.loading() && d.diff.is_some());
    let (gen_before, status_before) = (d.diff_gen, d.status.clone().unwrap());

    // A read that ended just now isn't due again, however long ago it started (a slow `git status`).
    d.last_status = Some(Instant::now() - Duration::from_secs(60));
    *d.status_ended.lock().unwrap() = Some(Instant::now());
    d.refresh_if_stale();
    assert!(!d.status_job.running(), "the interval ran from the start of a read");
    *d.status_ended.lock().unwrap() = Some(Instant::now() - Duration::from_secs(60));
    d.refresh_if_stale();
    assert!(d.status_job.running());
    settle(&mut d, |d| !d.status_job.running());
    assert!(!d.diff_job.running());
    assert_eq!(d.diff_gen, gen_before);
    assert!(std::sync::Arc::ptr_eq(&status_before, d.status.as_ref().unwrap()));

    append(&dir.join("a.txt"), "four\n");
    age(&dir.join("a.txt"), 30);
    *d.status_ended.lock().unwrap() = Some(Instant::now() - Duration::from_secs(60));
    d.refresh_if_stale();
    settle(&mut d, |d| !d.loading() && d.diff_gen > gen_before);
    assert!(!std::sync::Arc::ptr_eq(&status_before, d.status.as_ref().unwrap()));

    // A diff that failed (git timed out, the index was locked) is tried again on the timer, even
    // though the repository looks the same.
    settle(&mut d, |d| !d.loading());
    let sel = d.diff.as_ref().unwrap().0.clone();
    let failed: Result<FileDiff, String> = Err("git took too long".into());
    d.diff_hash = crate::git_diff::git::diff::content_hash(&failed);
    d.diff = Some((sel, std::sync::Arc::new(failed)));
    *d.status_ended.lock().unwrap() = Some(Instant::now() - Duration::from_secs(60));
    d.refresh_if_stale();
    settle(&mut d, |d| !d.loading() && d.diff.as_ref().is_some_and(|(_, r)| r.is_ok()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "a measurement, run by hand"]
fn measure_unchanged_status() {
    use crate::git_diff::git::status::{StatusCache, StatusLoad, load_status_cached};
    let Some(dir) = repo("measure") else { return };
    for i in 0..2000 {
        std::fs::write(dir.join(format!("f{i}.txt")), format!("{i}\nline\n")).unwrap();
    }
    sh(&dir, &["add", "."]);
    sh(&dir, &["-c", "user.name=nex", "-c", "user.email=nex@example.com", "commit", "-q", "-m", "many"]);
    for i in 0..300 {
        std::fs::write(dir.join(format!("f{i}.txt")), format!("{i}\nchanged\nmore\n")).unwrap();
    }
    for i in 0..200 {
        std::fs::write(dir.join(format!("u{i}.txt")), "new\nfile\n").unwrap();
        age(&dir.join(format!("u{i}.txt")), 60);
    }
    for i in 0..300 {
        age(&dir.join(format!("f{i}.txt")), 60);
    }
    let best = |f: &dyn Fn()| {
        (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                f();
                t.elapsed()
            })
            .min()
            .unwrap()
    };
    let full = best(&|| drop(load_status(&dir)));
    let cache = std::sync::Mutex::new(StatusCache::default());
    let StatusLoad::Changed { fingerprint: Some(fp), .. } = load_status_cached(&dir, &cache, None) else { panic!() };
    let same = best(&|| assert_eq!(load_status_cached(&dir, &cache, Some(fp)), StatusLoad::Unchanged));
    println!("load_status (old path): {full:?}; load_status_cached, unchanged: {same:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
