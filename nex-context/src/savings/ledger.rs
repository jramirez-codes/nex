//! Ledgers.
//!
//! STUB: `FileLedger` (the crediting rules, persisted through `savings::log`) comes in a later part.

use crate::Result;
use crate::ctx::Session;
use crate::savings::{CallRecord, Credit, FileTokens, Ledger};

/// Credits nothing and keeps nothing.
pub struct NoopLedger;

impl Ledger for NoopLedger {
    fn record(&mut self, _session: &Session, call: &CallRecord<'_>, _file_tokens: &FileTokens<'_>) -> Result<Credit> {
        Ok(Credit { returned_tokens: call.returned_tokens, baseline_tokens: 0 })
    }
}
