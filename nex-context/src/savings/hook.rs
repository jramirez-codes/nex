//! The savings hook the MCP dispatcher calls after encoding each successful tool response.

use crate::Result;
use crate::ctx::Ctx;
use crate::savings::{CallRecord, Credit};
use crate::wire::ToolResult;

/// Count `encoded` (what is sent for `result`) and record the call with the ledger, which
/// counts the whole files `result` stands in for as they are on disk under the store's root.
pub fn after_call(ctx: &mut Ctx, tool: &str, result: &ToolResult, encoded: &str) -> Result<Credit> {
    let call = CallRecord { tool, returned_tokens: ctx.tokenizer.count(encoded), files: &result.files };
    let root = ctx.store.root().to_path_buf();
    let tokenizer = ctx.tokenizer.as_ref();
    let file_tokens = |file: &str| std::fs::read_to_string(root.join(file)).ok().map(|text| tokenizer.count(&text));
    ctx.ledger.record(&ctx.session, &call, &file_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use crate::savings::{FileTokens, Ledger};
    use crate::store::SnapshotStore;

    #[test]
    fn counts_the_encoded_text() {
        let store = SnapshotStore::open_in_memory(std::path::Path::new(".")).unwrap();
        let mut ctx = Ctx::new(Box::new(store));
        let credit = after_call(&mut ctx, "t", &ToolResult::default(), "12345678").unwrap();
        assert_eq!(credit, Credit { returned_tokens: ctx.tokenizer.count("12345678"), baseline_tokens: 0 });
    }

    /// Credits every file with what `file_tokens` says it holds.
    struct CountsFiles;

    impl Ledger for CountsFiles {
        fn record(&mut self, _session: &Session, call: &CallRecord<'_>, file_tokens: &FileTokens<'_>) -> Result<Credit> {
            let baseline_tokens = call.files.iter().filter_map(|f| file_tokens(f)).sum();
            Ok(Credit { returned_tokens: call.returned_tokens, baseline_tokens })
        }
    }

    #[test]
    fn counts_whole_files_under_the_root() {
        let dir = tempfile::tempdir().unwrap();
        let text = "pub fn alpha() -> u32 {\n    1\n}\n";
        std::fs::write(dir.path().join("a.rs"), text).unwrap();
        let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(dir.path()).unwrap()));
        ctx.ledger = Box::new(CountsFiles);
        let result = ToolResult { files: vec!["a.rs".into(), "missing.rs".into()], ..ToolResult::default() };
        let credit = after_call(&mut ctx, "t", &result, "x").unwrap();
        assert_eq!(credit.baseline_tokens, ctx.tokenizer.count(text));
    }
}
