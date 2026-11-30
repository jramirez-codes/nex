//! Which files to index: everything under the root a language claims, skipping what
//! `.gitignore` (and `.ignore`, and hidden directories such as `.git` and `.nex-context`) hide.

use std::path::{Path, PathBuf};

use crate::Result;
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
///
/// STUB: returns no files until the indexing change fills it in.
pub fn walk(_root: &Path, _langs: &Languages) -> Result<Vec<SourceFile>> {
    Ok(Vec::new())
}
