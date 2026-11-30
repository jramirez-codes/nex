//! What responses cost and save: a [`Tokenizer`] counts the tokens sent, a [`Ledger`] credits
//! the whole files they stand in for, [`hook::after_call`] ties them to each tool call, and the
//! [`dashboard`] adds the ledger up for `nex-context savings`.
//!
//! ```text
//! savings/
//!   mod.rs        trait Tokenizer, trait Ledger, CallRecord, Credit, the defaults
//!   tokenizer.rs  Cl100k (tiktoken-rs cl100k_base), with CharsDiv4 as the fallback
//!   ledger.rs     FileLedger: the crediting rules, appending to the log; NoopLedger
//!   log.rs        the ledger's files: a JSON line per call, a file per session, old ones compacted
//!   hook.rs       after_call: what the MCP dispatcher calls after encoding a response
//!   dashboard.rs  `nex-context savings`: Today / Last 7 days / All time, text or JSON
//!   pricing.rs    per-model input prices, for the dashboard's USD
//!   localtime.rs  the local UTC offset at an instant (localtime_r), for the dashboard's days
//! ```

pub mod dashboard;
pub mod hook;
pub mod ledger;
pub mod localtime;
pub mod log;
pub mod pricing;
pub mod tokenizer;

use crate::Result;
use crate::ctx::Session;

/// Counts tokens.
pub trait Tokenizer: Send + Sync {
    fn name(&self) -> &'static str;
    fn count(&self, text: &str) -> usize;
}

/// One tool call, as the ledger sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallRecord<'a> {
    pub tool: &'a str,
    /// Tokens in the encoded response.
    pub returned_tokens: usize,
    /// Files the response stands in for (`ToolResult::files`).
    pub files: &'a [String],
}

/// What a call was credited with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Credit {
    pub returned_tokens: usize,
    /// Tokens of the whole files credited (0 when none were).
    pub baseline_tokens: usize,
}

impl Credit {
    pub fn saved_tokens(&self) -> usize {
        self.baseline_tokens.saturating_sub(self.returned_tokens)
    }
}

/// The tokens in the whole of a repository-relative file, or `None` when it can't be read.
pub type FileTokens<'a> = dyn Fn(&str) -> Option<usize> + 'a;

/// Keeps the savings tally.
pub trait Ledger: Send {
    /// Credit `call`. `file_tokens` counts a whole file; call it only for files being credited.
    fn record(&mut self, session: &Session, call: &CallRecord<'_>, file_tokens: &FileTokens<'_>) -> Result<Credit>;
}

/// The tokenizer `Ctx::new` uses.
pub fn default_tokenizer() -> Box<dyn Tokenizer> {
    Box::new(tokenizer::Cl100k)
}

/// The ledger `Ctx::new` uses: a [`ledger::FileLedger`] in [`log::ledger_dir`], when that is
/// known. Unit tests never write to the user's ledger.
pub fn default_ledger() -> Box<dyn Ledger> {
    if cfg!(test) {
        return Box::new(ledger::NoopLedger);
    }
    match log::ledger_dir() {
        Some(dir) => Box::new(ledger::FileLedger::new(dir)),
        None => Box::new(ledger::NoopLedger),
    }
}
