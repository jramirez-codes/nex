//! The savings hook the MCP dispatcher calls after encoding each successful tool response.

use crate::Result;
use crate::ctx::Ctx;
use crate::savings::{CallRecord, Credit};

/// Count `encoded` (what was sent) and record the call with the ledger, which credits the whole
/// `files` the reply stands in for with the tokens counted when they were indexed (cl100k, see
/// `index::extract::file_record`). Nothing is read from disk; a file not in the index counts
/// as unknown.
pub fn after_call(ctx: &mut Ctx, tool: &str, files: &[String], encoded: &str) -> Result<Credit> {
    let call = CallRecord { tool, returned_tokens: ctx.tokenizer.count(encoded), files };
    let store = ctx.store.as_ref();
    let file_tokens = |file: &str| store.file(file).ok().flatten().map(|record| record.tokens as usize);
    ctx.ledger.record(&ctx.session, &call, &file_tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;
    use crate::lang::Languages;
    use crate::savings::tokenizer::Cl100k;
    use crate::savings::{FileTokens, Ledger, Tokenizer};
    use crate::store::SnapshotStore;

    #[test]
    fn counts_the_encoded_text() {
        let store = SnapshotStore::open_in_memory(std::path::Path::new(".")).unwrap();
        let mut ctx = Ctx::new(Box::new(store));
        let credit = after_call(&mut ctx, "t", &[], "12345678").unwrap();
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

    const SOURCE: &str = "pub fn alpha() -> u32 {\n    1\n}\n";

    /// A context over an index of a directory holding `a.rs`, with a [`CountsFiles`] ledger.
    fn indexed() -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), SOURCE).unwrap();
        let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
        crate::index::index_repo(dir.path(), &mut store, &Languages::all()).unwrap();
        let mut ctx = Ctx::new(Box::new(store));
        ctx.ledger = Box::new(CountsFiles);
        (dir, ctx)
    }

    #[test]
    fn credits_indexed_files_with_their_whole_token_count() {
        let (_dir, mut ctx) = indexed();
        let credit = after_call(&mut ctx, "t", &["a.rs".into(), "missing.rs".into()], "x").unwrap();
        assert_eq!(credit.baseline_tokens, Cl100k.count(SOURCE));
    }

    #[test]
    fn does_not_read_the_files() {
        let (dir, mut ctx) = indexed();
        std::fs::remove_file(dir.path().join("a.rs")).unwrap();
        let credit = after_call(&mut ctx, "t", &["a.rs".into()], "x").unwrap();
        assert_eq!(credit.baseline_tokens, Cl100k.count(SOURCE));
    }
}
