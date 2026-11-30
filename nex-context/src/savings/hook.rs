//! The savings hook the MCP dispatcher calls after encoding each successful tool response.

use crate::Result;
use crate::ctx::Ctx;
use crate::savings::{CallRecord, Credit};
use crate::wire::ToolResult;

/// Count `encoded` (what is sent for `result`) and record the call with the ledger.
pub fn after_call(ctx: &mut Ctx, tool: &str, result: &ToolResult, encoded: &str) -> Result<Credit> {
    let call = CallRecord { tool, returned_tokens: ctx.tokenizer.count(encoded), files: &result.files };
    ctx.ledger.record(&ctx.session, &call)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::SnapshotStore;

    #[test]
    fn counts_the_encoded_text() {
        let store = SnapshotStore::open_in_memory(std::path::Path::new(".")).unwrap();
        let mut ctx = Ctx::new(Box::new(store));
        let credit = after_call(&mut ctx, "t", &ToolResult::default(), "12345678").unwrap();
        assert_eq!(credit, Credit { returned_tokens: 2, baseline_tokens: 0 });
    }
}
