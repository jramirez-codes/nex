//! Ledgers.

use crate::Result;
use crate::ctx::Session;
use crate::savings::{CallRecord, Credit, Ledger};

/// Credits nothing and keeps nothing.
pub struct NoopLedger;

impl Ledger for NoopLedger {
    fn record(&mut self, _session: &Session, call: &CallRecord<'_>) -> Result<Credit> {
        Ok(Credit { returned_tokens: call.returned_tokens, baseline_tokens: 0 })
    }
}
