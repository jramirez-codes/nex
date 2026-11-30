//! Pure functions over a [`Store`](crate::store::Store): what the tools ask the index. Every
//! query takes a [`Page`] (a row `limit`, a `max_tokens` budget and a `cursor`) and returns a
//! [`Paged`], so no response can grow without bound.
//!
//! ```text
//! query/
//!   mod.rs            Page, Paged, Budget, Ref, ChainStep
//!   outline.rs        the repository's files and their top-level symbols
//!   summary.rs        one file's symbols: signatures and docs, no bodies
//!   symbol_source.rs  one symbol's source
//!   callers.rs        who calls a symbol
//!   usages.rs         every reference to a symbol
//!   call_chain.rs     what a symbol calls, transitively
//!   search.rs         symbols by name
//! ```

pub mod call_chain;
pub mod callers;
pub mod outline;
pub mod search;
pub mod summary;
pub mod symbol_source;
pub mod usages;

use serde_json::Value;

use crate::model::{Edge, Node};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::{Error, Result};

/// Where repository-relative `file` is on disk.
pub fn disk_path(store: &dyn Store, file: &str) -> std::path::PathBuf {
    file.split('/').fold(store.root().to_path_buf(), |p, part| p.join(part))
}

/// The contents of indexed file `file`, if they are still what was indexed. `Error::Stale` when
/// the file changed, is gone or unreadable, or isn't indexed but is on disk (created since; the
/// refresh then decides whether the index takes it); `NotFound` when
/// it is neither indexed nor on disk. Queries that read source or report spans call this, so
/// they never slice a file at offsets from an older version.
pub fn read_indexed(store: &dyn Store, file: &str) -> Result<Vec<u8>> {
    let path = disk_path(store, file);
    let stale = || Error::Stale { files: vec![file.to_string()] };
    let Some(record) = store.file(file)? else {
        return Err(if path.is_file() { stale() } else { Error::NotFound(format!("file {file} is not indexed")) });
    };
    // Gone, or unreadable now (permissions): stale either way, and refreshing drops it.
    let Ok(bytes) = std::fs::read(path) else {
        return Err(stale());
    };
    if bytes.len() as u64 != record.bytes || crate::index::extract::content_hash(&bytes) != record.hash {
        return Err(stale());
    }
    Ok(bytes)
}

/// How much a query may return, and where to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// At most this many items.
    pub limit: usize,
    /// At most about this many tokens of item text (see [`Budget`]).
    pub max_tokens: usize,
    /// Where the previous page stopped: a [`Paged::next_cursor`], or `None` for the first page.
    pub cursor: Option<String>,
}

impl Page {
    pub const DEFAULT_LIMIT: usize = 50;
    pub const MAX_LIMIT: usize = 500;
    pub const DEFAULT_MAX_TOKENS: usize = 4000;
    pub const MAX_MAX_TOKENS: usize = 32_000;

    /// `limit`, `max_tokens` and `cursor` from a tool call's arguments, with defaults for those
    /// missing and the maxima applied. Wrongly typed values are an `InvalidArgs` error.
    pub fn from_args(args: &Value) -> Result<Page> {
        let num = |key: &str, default: usize, max: usize| -> Result<usize> {
            match args.get(key) {
                None | Some(Value::Null) => Ok(default),
                Some(v) => match v.as_u64() {
                    Some(n) if n > 0 => Ok((n as usize).min(max)),
                    _ => Err(Error::InvalidArgs(format!("{key} must be a positive integer"))),
                },
            }
        };
        let cursor = match args.get("cursor") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err(Error::InvalidArgs("cursor must be a string".into())),
        };
        Ok(Page {
            limit: num("limit", Self::DEFAULT_LIMIT, Self::MAX_LIMIT)?,
            max_tokens: num("max_tokens", Self::DEFAULT_MAX_TOKENS, Self::MAX_MAX_TOKENS)?,
            cursor,
        })
    }

    /// The item offset the cursor stands for (0 without one). Cursors are decimal offsets, but
    /// callers treat them as opaque.
    pub fn offset(&self) -> Result<usize> {
        match &self.cursor {
            None => Ok(0),
            Some(c) => c.parse().map_err(|_| Error::InvalidArgs(format!("bad cursor {c:?}"))),
        }
    }

    /// The cursor for a page starting at item `offset`.
    pub fn cursor_at(offset: usize) -> String {
        offset.to_string()
    }
}

impl Default for Page {
    fn default() -> Self {
        Page { limit: Self::DEFAULT_LIMIT, max_tokens: Self::DEFAULT_MAX_TOKENS, cursor: None }
    }
}

/// One page of a query's results.
#[derive(Debug, Clone, PartialEq)]
pub struct Paged<T> {
    pub items: Vec<T>,
    /// The cursor for the next page; `None` when this is the last.
    pub next_cursor: Option<String>,
    /// Items were dropped or cut short to fit the token budget.
    pub truncated: bool,
}

impl<T> Paged<T> {
    pub fn empty() -> Self {
        Paged { items: Vec::new(), next_cursor: None, truncated: false }
    }
}

/// A token budget being spent.
pub struct Budget<'a> {
    tokenizer: &'a dyn Tokenizer,
    left: usize,
}

impl<'a> Budget<'a> {
    pub fn new(tokenizer: &'a dyn Tokenizer, max_tokens: usize) -> Self {
        Budget { tokenizer, left: max_tokens }
    }

    /// Spend `text`'s tokens if they fit, and say whether they did. Nothing is spent when they
    /// don't.
    pub fn take(&mut self, text: &str) -> bool {
        let n = self.tokenizer.count(text);
        if n > self.left {
            return false;
        }
        self.left -= n;
        true
    }

    pub fn left(&self) -> usize {
        self.left
    }
}

/// A reference to a symbol, with the node it comes from (callers, usages).
#[derive(Debug, Clone, PartialEq)]
pub struct Ref {
    pub edge: Edge,
    /// The node the edge comes from.
    pub node: Node,
}

/// One step of a call chain.
#[derive(Debug, Clone, PartialEq)]
pub struct ChainStep {
    /// 1 for what the starting symbol calls directly, 2 for what those call, ….
    pub depth: usize,
    pub edge: Edge,
    /// The node called.
    pub node: Node,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::savings::tokenizer::CharsDiv4;
    use serde_json::json;

    #[test]
    fn page_from_args() {
        assert_eq!(Page::from_args(&json!({})).unwrap(), Page::default());
        let p = Page::from_args(&json!({"limit": 5, "max_tokens": 100, "cursor": "10"})).unwrap();
        assert_eq!((p.limit, p.max_tokens, p.offset().unwrap()), (5, 100, 10));
        assert_eq!(Page::from_args(&json!({"limit": 100_000})).unwrap().limit, Page::MAX_LIMIT);
        assert!(Page::from_args(&json!({"limit": 0})).is_err());
        assert!(Page::from_args(&json!({"limit": "5"})).is_err());
        assert!(Page::from_args(&json!({"cursor": 3})).is_err());
        let bad = Page { cursor: Some("x".into()), ..Page::default() };
        assert!(bad.offset().is_err());
    }

    #[test]
    fn budget_spends_only_what_fits() {
        let mut b = Budget::new(&CharsDiv4, 3);
        assert!(b.take("12345678"));
        assert!(!b.take("12345678"));
        assert_eq!(b.left(), 1);
        assert!(b.take("1234"));
        assert_eq!(b.left(), 0);
    }
}
