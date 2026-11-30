//! What a symbol calls (or what calls it), transitively.
//!
//! STUB: a later change fills it in.

use crate::query::{ChainStep, Page, Paged};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// The depth `get_call_chain` uses when the call gives none.
pub const DEFAULT_DEPTH: usize = 3;
/// The deepest a chain goes; larger requests are clamped to it.
pub const MAX_DEPTH: usize = 6;

/// Which way a chain follows `calls` edges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// What the symbol calls, then what those call, …
    Callees,
    /// Who calls the symbol, then who calls those, …
    Callers,
}

impl Direction {
    /// `"callees"` / `"callers"`: the `direction` argument.
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::Callees => "callees",
            Direction::Callers => "callers",
        }
    }

    pub fn parse(s: &str) -> Option<Direction> {
        [Direction::Callees, Direction::Callers].into_iter().find(|d| d.as_str() == s)
    }
}

/// The `calls` edges reachable from node `id` in `direction`, breadth first, down to `depth`
/// levels.
pub fn call_chain(
    _store: &dyn Store,
    _tokenizer: &dyn Tokenizer,
    _id: &str,
    _direction: Direction,
    _depth: usize,
    _page: &Page,
) -> Result<Paged<ChainStep>> {
    Err(Error::NotImplemented("call_chain"))
}
