//! What responses cost and save: a [`Tokenizer`] counts the tokens sent, a [`Ledger`] credits
//! the whole files they stand in for, and [`hook::after_call`] ties them to each tool call.
//!
//! ```text
//! savings/
//!   mod.rs        trait Tokenizer, trait Ledger, CallRecord, Credit, the defaults
//!   tokenizer.rs  CharsDiv4 (a later change adds tiktoken)
//!   ledger.rs     NoopLedger (a later change adds the persistent one)
//!   hook.rs       after_call: what the MCP dispatcher calls after encoding a response
//! ```

pub mod hook;
pub mod ledger;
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

/// Keeps the savings tally.
pub trait Ledger: Send {
    fn record(&mut self, session: &Session, call: &CallRecord<'_>) -> Result<Credit>;
}

pub fn default_tokenizer() -> Box<dyn Tokenizer> {
    Box::new(tokenizer::CharsDiv4)
}

pub fn default_ledger() -> Box<dyn Ledger> {
    Box::new(ledger::NoopLedger)
}
