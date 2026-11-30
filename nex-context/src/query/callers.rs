//! Who calls a symbol.
//!
//! STUB: a later change fills it in.

use crate::query::{Page, Paged, Ref};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// The nodes with a `calls` edge into node `id`, highest confidence first.
pub fn callers(_store: &dyn Store, _tokenizer: &dyn Tokenizer, _id: &str, _page: &Page) -> Result<Paged<Ref>> {
    Err(Error::NotImplemented("callers"))
}
