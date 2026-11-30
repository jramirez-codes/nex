//! Which files to index: everything under the root a language claims, skipping what
//! `.gitignore` (and `.ignore`, and hidden directories such as `.git` and `.nex-context`) hide.

use std::path::{Path, PathBuf};

use ignore::WalkBuilder;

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

/// Every indexable file under `root`, sorted by `rel`.
pub fn walk(root: &Path, langs: &Languages) -> Result<Vec<SourceFile>> {
    let entries = WalkBuilder::new(root).hidden(true).git_ignore(true).git_exclude(true).ignore(true).parents(true).require_git(false).build();
    let mut files: Vec<SourceFile> = entries.filter_map(|entry| source_file(root, &entry.ok()?, langs)).collect();
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(files)
}

/// The file at `rel` (repository-relative, `/`-separated) as a file to index, if it is one: it
/// exists, a language claims it and it isn't too large. (Ignore files aren't consulted: this is
/// for a file already in the index.)
pub fn source_file_at(root: &Path, rel: &str, langs: &Languages) -> Option<SourceFile> {
    let abs = rel.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
    let meta = std::fs::metadata(&abs).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let lang = langs.for_path(&abs)?.id();
    Some(SourceFile { rel: rel.to_string(), abs, lang })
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
}
