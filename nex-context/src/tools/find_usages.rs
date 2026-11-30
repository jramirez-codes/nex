//! `find_usages`: Every reference to a symbol: file, line and the signature of the symbol it is in.

use serde_json::Value;

use crate::Result;
use crate::ctx::Ctx;
use crate::query::usages::usages;
use crate::query::{Page, find_symbol};
use crate::tools::tables::{refs_table, unique_files};
use crate::tools::{Args, Tool, schema, selector, selector_props};
use crate::wire::{Block, ToolResult};

pub struct FindUsages;

impl Tool for FindUsages {
    fn name(&self) -> &'static str {
        "find_usages"
    }

    fn description(&self) -> &'static str {
        "Every reference to a symbol (calls, type uses, impls): file, line and the signature of the symbol it is in, most certain first. Use it instead of grepping for a name and opening the files."
    }

    fn schema(&self) -> serde_json::Value {
        schema(Value::Object(selector_props()), &[])
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let target = find_symbol(ctx.store.as_ref(), &selector(ctx.store.root(), &args)?)?;
        let found = usages(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &target.id, &page)?;
        let files = unique_files(found.items.iter().map(|r| r.node.file.as_str()));
        Ok(ToolResult {
            blocks: vec![Block::Table(refs_table("usages", &found.items))],
            next_cursor: found.next_cursor,
            truncated: found.truncated,
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::query::test_support::fixture_ctx;
    use crate::wire::{Cell, Table};
    use serde_json::json;

    fn table(result: &ToolResult) -> &Table {
        let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
        table
    }

    #[test]
    fn lists_the_usages_of_a_name_or_id() {
        let (_dir, ctx) = fixture_ctx();
        let result = FindUsages.run(&ctx, json!({"name": "Token"})).unwrap();
        let found = table(&result);
        assert_eq!((found.name.as_str(), found.rows.len()), ("usages", 2));
        assert_eq!(result.files, ["src/parser.rs"]);
        assert_eq!(FindUsages.run(&ctx, json!({"id": "src/parser.rs::Token"})).unwrap(), result);
    }

    #[test]
    fn a_file_settles_an_ambiguous_name() {
        let (_dir, ctx) = fixture_ctx();
        let result = FindUsages.run(&ctx, json!({"name": "new", "file": "src/parser.rs"})).unwrap();
        assert!(table(&result).rows.iter().any(|r| r[4] == Cell::from("src/lib.rs::run")));
    }

    #[test]
    fn explains_a_bad_selector() {
        let (_dir, ctx) = fixture_ctx();
        assert!(matches!(FindUsages.run(&ctx, json!({"name": "no_such"})), Err(Error::NotFound(_))));
        assert!(matches!(FindUsages.run(&ctx, json!({})), Err(Error::InvalidArgs(_))));
        assert!(matches!(FindUsages.run(&ctx, json!({"name": "new"})), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn pages_and_keeps_to_the_budget() {
        let (_dir, ctx) = fixture_ctx();
        let first = FindUsages.run(&ctx, json!({"name": "Token", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        let second = FindUsages.run(&ctx, json!({"name": "Token", "limit": 1, "cursor": "1"})).unwrap();
        assert_eq!(second.next_cursor, None);
        assert_eq!((table(&first).rows.len(), table(&second).rows.len()), (1, 1));
        assert_ne!(table(&first).rows, table(&second).rows);
        assert!(FindUsages.run(&ctx, json!({"name": "Token", "max_tokens": 1})).unwrap().truncated);
    }

    #[test]
    fn is_available() {
        assert!(FindUsages.available());
    }
}
