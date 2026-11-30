//! What a symbol calls, transitively.
//!
//! STUB: a later change fills it in.

use crate::query::{ChainStep, Page, Paged};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// The calls out of node `id`, breadth first, down to `depth` levels.
pub fn call_chain(_store: &dyn Store, _tokenizer: &dyn Tokenizer, _id: &str, _depth: usize, _page: &Page) -> Result<Paged<ChainStep>> {
    Err(Error::NotImplemented("call_chain"))
}
