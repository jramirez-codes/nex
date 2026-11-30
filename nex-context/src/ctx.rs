//! [`Ctx`]: what a tool call needs. Built once by `serve` (or a test) and passed explicitly, so
//! nothing in the crate keeps global state.

use crate::lang::Languages;
use crate::savings::{Ledger, Tokenizer};
use crate::store::Store;

/// One MCP connection (or one CLI run): the ledger credits each file once per session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
}

impl Session {
    /// A session id unique to this process and moment.
    pub fn new() -> Self {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        Session { id: format!("{}-{nanos}", std::process::id()) }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

/// Everything a tool call needs. Tools get `&Ctx`; only the dispatcher's savings hook needs
/// `&mut` (for the ledger).
pub struct Ctx {
    pub store: Box<dyn Store>,
    /// The languages the store is indexed with, for bringing files up to date.
    pub langs: Languages,
    /// Index the repository before the next tool call (`serve` sets it, so `initialize` is
    /// answered at once). Cleared once an index run succeeds.
    pub index_pending: bool,
    /// When set, every tool call fails with this message (`serve` started outside any
    /// repository, where indexing would walk a whole home directory).
    pub call_error: Option<String>,
    pub tokenizer: Box<dyn Tokenizer>,
    pub ledger: Box<dyn Ledger>,
    pub session: Session,
}

impl Ctx {
    /// A context over `store` with the default tokenizer and ledger.
    pub fn new(store: Box<dyn Store>) -> Self {
        Ctx {
            store,
            langs: Languages::all(),
            index_pending: false,
            call_error: None,
            tokenizer: crate::savings::default_tokenizer(),
            ledger: crate::savings::default_ledger(),
            session: Session::new(),
        }
    }
}
