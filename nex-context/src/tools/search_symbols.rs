//! `search_symbols`: Symbols whose name matches a pattern, with where they are and their signatures.

use serde_json::json;

use crate::ctx::Ctx;
use crate::model::NodeKind;
use crate::query::Page;
use crate::query::search::search;
use crate::tools::tables::{symbols_table, unique_files};
use crate::tools::{Args, Tool, opt_str, req_str, schema};
use crate::wire::{Block, ToolResult};
use crate::{Error, Result};

pub struct SearchSymbols;

impl Tool for SearchSymbols {
    fn name(&self) -> &'static str {
        "search_symbols"
    }

    fn description(&self) -> &'static str {
        "Find symbols by name: exact, prefix, substring and camelCase/snake_case subword matches, best first, with file, lines and signature. Use it instead of grep to find where something is defined."
    }

    fn schema(&self) -> serde_json::Value {
        let kinds = NodeKind::ALL.map(|k| k.as_str());
        schema(
            json!({
                "pattern": {"type": "string", "description": "A name, part of one, or subwords: parse, Parser::new, next_tok."},
                "kind": {"type": "string", "enum": kinds, "description": "Only symbols of this kind."},
                "path": {"type": "string", "description": "Only files whose path starts with this."}
            }),
            &["pattern"],
        )
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let pattern = req_str(&args, "pattern")?;
        let kind = opt_str(&args, "kind")?.map(|k| NodeKind::parse(&k).ok_or_else(|| Error::InvalidArgs(format!("unknown kind {k}")))).transpose()?;
        // A path prefix, not a file: `src/` or `src/qu`, so only spelled the way the index does.
        let path = opt_str(&args, "path")?.map(|p| {
            let p = p.replace('\\', "/");
            p.strip_prefix("./").unwrap_or(&p).to_string()
        });
        let found = search(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &pattern, kind, path.as_deref(), &page)?;
        let files = unique_files(found.items.iter().map(|n| n.file.as_str()));
        Ok(ToolResult { blocks: vec![Block::Table(symbols_table(&found.items))], next_cursor: found.next_cursor, truncated: found.truncated, files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::test_support::fixture_ctx;
    use crate::wire::{Cell, Table};

    fn table(result: &ToolResult) -> &Table {
        let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
        table
    }

    #[test]
    fn returns_a_symbols_table() {
        let (_dir, ctx) = fixture_ctx();
        let result = SearchSymbols.run(&ctx, json!({"pattern": "helper"})).unwrap();
        assert_eq!(table(&result).name, "symbols");
        assert_eq!(table(&result).rows[0][0], Cell::from("src/util.rs::helper"));
        assert_eq!(result.files, ["src/util.rs"]);
        let one = SearchSymbols.run(&ctx, json!({"pattern": "Parser", "kind": "struct"})).unwrap();
        assert_eq!(table(&one).rows.len(), 1);
    }

    #[test]
    fn pages_and_keeps_to_the_budget() {
        let (_dir, ctx) = fixture_ctx();
        let first = SearchSymbols.run(&ctx, json!({"pattern": "p", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        assert!(SearchSymbols.run(&ctx, json!({"pattern": "p", "max_tokens": 1})).unwrap().truncated);
    }

    #[test]
    fn refuses_bad_arguments() {
        let (_dir, ctx) = fixture_ctx();
        for args in [json!({"kind": "nope", "pattern": "x"}), json!({})] {
            assert!(matches!(SearchSymbols.run(&ctx, args), Err(Error::InvalidArgs(_))));
        }
        assert!(SearchSymbols.available());
    }
}
