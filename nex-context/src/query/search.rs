//! Symbols by name.
//!
//! STUB: a later change fills it in.

use crate::model::{Node, NodeKind};
use crate::query::{Page, Paged};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// Nodes whose name or qualified name matches `pattern`, best match first, of `kind` if given
/// and only in files whose path starts with `path_prefix` if given.
pub fn search(
    _store: &dyn Store,
    _tokenizer: &dyn Tokenizer,
    _pattern: &str,
    _kind: Option<NodeKind>,
    _path_prefix: Option<&str>,
    _page: &Page,
) -> Result<Paged<Node>> {
    Err(Error::NotImplemented("search"))
}
