//! Every reference to a symbol.
//!
//! STUB: a later change fills it in.

use crate::query::{Page, Paged, Ref};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// The nodes with any edge into node `id`, highest confidence first.
pub fn usages(_store: &dyn Store, _tokenizer: &dyn Tokenizer, _id: &str, _page: &Page) -> Result<Paged<Ref>> {
    Err(Error::NotImplemented("usages"))
}
