//! The repository outline: its files, each with its symbol count and top-level symbols.

use crate::Result;
use crate::model::FileRecord;
use crate::query::{Page, Paged};
use crate::savings::Tokenizer;
use crate::store::Store;

/// One file in the outline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    pub file: FileRecord,
    /// Every symbol in the file.
    pub symbols: usize,
    /// Qualified names of the symbols not nested in another, in source order.
    pub top_level: Vec<String>,
}

/// Files whose path starts with `prefix` (all when `None`), sorted by path.
///
/// STUB: returns nothing until the query change fills it in.
pub fn outline(_store: &dyn Store, _tokenizer: &dyn Tokenizer, _prefix: Option<&str>, _page: &Page) -> Result<Paged<OutlineEntry>> {
    Ok(Paged::empty())
}
