//! Which files to index: everything under the root a language claims, skipping what
//! `.gitignore` (and `.ignore`, and hidden directories such as `.git` and `.nex-context`) hide.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use ignore::{WalkBuilder, WalkState};

use crate::Result;
use crate::index::MAX_FILE_BYTES;
use crate::lang::Languages;

/// A file to index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    /// Repository-relative, `/`-separated on every OS.
    pub rel: String,
    pub abs: PathBuf,
    /// The [`Language::id`](crate::lang::Language::id) that claims it.
    pub lang: &'static str,
}

/// Every indexable file under `root`, sorted by `rel`. The directories are walked in parallel.
pub fn walk(root: &Path, langs: &Languages) -> Result<Vec<SourceFile>> {
    let found = Mutex::new(Vec::new());
    walker(root).build_parallel().run(|| {
        Box::new(|entry| {
            if let Some(file) = entry.ok().and_then(|entry| source_file(root, &entry, langs)) {
                found.lock().unwrap_or_else(PoisonError::into_inner).push(file);
            }
            WalkState::Continue
        })
    });
    let mut files = found.into_inner().unwrap_or_else(PoisonError::into_inner);
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(files)
}

/// The walker [`walk`] uses, from `root`: one place for the rules on what is indexed.
fn walker(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder.hidden(true).git_ignore(true).git_exclude(true).ignore(true).parents(true).require_git(false);
    builder
}

/// The file at `rel` (repository-relative, `/`-separated) as a file to index, if [`walk`] would
/// index it: a plain path inside `root` (no `..`, `.` or empty parts), not hidden or ignored, that
/// a language claims and that isn't too large. It walks only the directories on the way to it.
pub fn source_file_at(root: &Path, rel: &str, langs: &Languages) -> Option<SourceFile> {
    if rel.split('/').any(|part| matches!(part, "" | "." | "..") || part.contains('\\')) {
        return None;
    }
    let target = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
    let on_the_way = target.clone();
    let found = walker(root)
        .filter_entry(move |entry| on_the_way.starts_with(entry.path()))
        .build()
        .filter_map(|entry| entry.ok())
        .find(|entry| entry.path() == target)?;
    source_file(root, &found, langs)
}

/// `entry` as a file to index, if it is one.
fn source_file(root: &Path, entry: &ignore::DirEntry, langs: &Languages) -> Option<SourceFile> {
    if !entry.file_type()?.is_file() {
        return None;
    }
    let lang = langs.for_path(entry.path())?.id();
    if entry.metadata().ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let parts: Vec<_> = entry.path().strip_prefix(root).ok()?.iter().map(|p| p.to_string_lossy()).collect();
    Some(SourceFile { rel: parts.join("/"), abs: entry.path().to_path_buf(), lang })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, rel: &str, contents: &[u8]) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    }

    fn rels(root: &Path) -> Vec<String> {
        walk(root, &Languages::all()).unwrap().into_iter().map(|f| f.rel).collect()
    }

    #[test]
    fn ignored_hidden_and_unknown_files_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, ".gitignore", b"ignored/\n");
        for rel in ["z.rs", "ignored/x.rs", ".hidden/y.rs", "README.md", "a/b/c.rs"] {
            write(root, rel, b"fn f() {}\n");
        }
        assert_eq!(rels(root), ["a/b/c.rs", "z.rs"]);
        let found = walk(root, &Languages::all()).unwrap();
        assert_eq!(found[0].lang, "rust");
        assert_eq!(found[0].abs, root.join("a").join("b").join("c.rs"));
    }

    #[test]
    fn files_over_the_size_limit_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "at.rs", &vec![b' '; MAX_FILE_BYTES as usize]);
        write(dir.path(), "over.rs", &vec![b' '; MAX_FILE_BYTES as usize + 1]);
        assert_eq!(rels(dir.path()), ["at.rs"]);
    }

    #[test]
    fn a_single_file_follows_the_same_rules_as_the_walk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (path, text) in [(".gitignore", "ignored/\n"), ("ignored/x.rs", ""), (".hidden/y.rs", ""), ("a/b.rs", ""), ("README.md", "")] {
            let full = root.join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, text).unwrap();
        }
        let langs = Languages::all();
        assert_eq!(source_file_at(root, "a/b.rs", &langs).map(|f| f.rel), Some("a/b.rs".into()));
        for path in ["ignored/x.rs", ".hidden/y.rs", "README.md", "a/missing.rs", "a/../a/b.rs", "./a/b.rs", "a//b.rs"] {
            assert!(source_file_at(root, path, &langs).is_none(), "{path}");
        }
    }
}
