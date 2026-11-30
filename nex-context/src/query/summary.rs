//! A file's summary: its symbols' signatures and docs, no bodies.

use crate::Result;
use crate::model::Node;
use crate::query::{Page, Paged};
use crate::savings::Tokenizer;
use crate::store::Store;

/// The symbols of `file` (repository-relative), in source order. `NotFound` when the file is
/// not in the index.
///
/// STUB: returns nothing until the query change fills it in.
pub fn summary(_store: &dyn Store, _tokenizer: &dyn Tokenizer, _file: &str, _page: &Page) -> Result<Paged<Node>> {
    Ok(Paged::empty())
}
