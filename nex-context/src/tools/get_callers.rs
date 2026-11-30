//! `get_callers`: Who calls a function or method: file, line and the caller's signature.

use serde_json::Value;

use crate::Result;
use crate::ctx::Ctx;
use crate::query::callers::callers;
use crate::query::{Page, find_symbol};
use crate::tools::tables::{refs_table, unique_files};
use crate::tools::{Args, Tool, schema, selector, selector_props};
use crate::wire::{Block, ToolResult};

pub struct GetCallers;

impl Tool for GetCallers {
    fn name(&self) -> &'static str {
        "get_callers"
    }

    fn description(&self) -> &'static str {
        "Who calls a function or method: file, line and the caller's signature, most certain first. Use it instead of grepping for call sites."
    }

    fn schema(&self) -> serde_json::Value {
        schema(Value::Object(selector_props()), &[])
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let target = find_symbol(ctx.store.as_ref(), &selector(ctx.store.root(), &args)?)?;
        let found = callers(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &target.id, &page)?;
        let files = unique_files(found.items.iter().map(|r| r.node.file.as_str()));
        Ok(ToolResult {
            blocks: vec![Block::Table(refs_table("callers", &found.items))],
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
    fn lists_the_callers_of_a_name_or_id() {
        let (_dir, ctx) = fixture_ctx();
        let result = GetCallers.run(&ctx, json!({"name": "helper"})).unwrap();
        let found = table(&result);
        assert_eq!(found.name, "callers");
        let columns: Vec<_> = found.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(columns, ["file", "line", "kind", "confidence", "from", "signature"]);
        assert_eq!(found.rows.len(), 2);
        let row = found.rows.iter().find(|r| r[4] == Cell::from("src/lib.rs::Config::new")).unwrap();
        assert_eq!((&row[1], &row[5]), (&Cell::Int(14), &Cell::from("pub fn new(name: &str) -> Self")));
        assert_eq!(result.files, ["src/lib.rs", "src/parser.rs"]);
        assert_eq!(GetCallers.run(&ctx, json!({"id": "src/util.rs::helper"})).unwrap(), result);
    }

    #[test]
    fn a_file_settles_an_ambiguous_name() {
        let (_dir, ctx) = fixture_ctx();
        let result = GetCallers.run(&ctx, json!({"name": "new", "file": "src/parser.rs"})).unwrap();
        assert!(table(&result).rows.iter().any(|r| r[4] == Cell::from("src/lib.rs::run")));
    }

    #[test]
    fn explains_a_bad_selector() {
        let (_dir, ctx) = fixture_ctx();
        assert!(matches!(GetCallers.run(&ctx, json!({"name": "no_such"})), Err(Error::NotFound(_))));
        assert!(matches!(GetCallers.run(&ctx, json!({})), Err(Error::InvalidArgs(_))));
        assert!(matches!(GetCallers.run(&ctx, json!({"name": "new"})), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn pages_and_keeps_to_the_budget() {
        let (_dir, ctx) = fixture_ctx();
        let first = GetCallers.run(&ctx, json!({"name": "helper", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        let second = GetCallers.run(&ctx, json!({"name": "helper", "limit": 1, "cursor": "1"})).unwrap();
        assert_eq!(second.next_cursor, None);
        assert_eq!((table(&first).rows.len(), table(&second).rows.len()), (1, 1));
        assert_ne!(table(&first).rows, table(&second).rows);
        assert!(GetCallers.run(&ctx, json!({"name": "helper", "max_tokens": 1})).unwrap().truncated);
    }

    #[test]
    fn is_available() {
        assert!(GetCallers.available());
    }
}
