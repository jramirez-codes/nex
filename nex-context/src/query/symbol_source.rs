//! A symbol's source code, read from the file on disk at the indexed span.

use crate::Result;
use crate::model::Node;
use crate::query::{Page, Paged};
use crate::savings::Tokenizer;
use crate::store::Store;

/// Which symbol(s) to fetch: by `id`, or by `name` (a bare or qualified name), optionally only
/// in `file`. At least one of `id` and `name` is set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SymbolSelector {
    pub id: Option<String>,
    pub name: Option<String>,
    pub file: Option<String>,
}

/// A symbol and its source.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolSource {
    pub node: Node,
    pub source: String,
    /// `source` was cut short to fit the token budget.
    pub truncated: bool,
}

/// The source of every symbol `selector` matches.
///
/// STUB: returns nothing until the query change fills it in.
pub fn symbol_source(_store: &dyn Store, _tokenizer: &dyn Tokenizer, _selector: &SymbolSelector, _page: &Page) -> Result<Paged<SymbolSource>> {
    Ok(Paged::empty())
}
