//! `find_usages` and `get_callers`: the references into a symbol, one tool type for both.

use serde_json::Value;

use crate::Result;
use crate::ctx::Ctx;
use crate::query::{Page, Paged, Ref, find_symbol};
use crate::savings::Tokenizer;
use crate::store::Store;
use crate::tools::tables::{refs_table, unique_files};
use crate::tools::{Args, Tool, schema, selector, selector_props};
use crate::wire::{Block, ToolResult};

/// The query behind a [`RefsTool`]: a page of the references into the symbol with this id.
type RefsQuery = fn(&dyn Store, &dyn Tokenizer, &str, &Page) -> Result<Paged<Ref>>;

/// A tool listing the references into the symbol its arguments select.
pub struct RefsTool {
    name: &'static str,
    description: &'static str,
    /// The table name: "usages" or "callers".
    table: &'static str,
    query: RefsQuery,
}

pub const FIND_USAGES: RefsTool = RefsTool {
    name: "find_usages",
    description: "Every reference to a symbol (calls, type uses, impls): line, the id of the symbol it is in (file::name) and that symbol's signature, most certain first. Use it instead of grepping for a name and opening the files.",
    table: "usages",
    query: crate::query::usages::usages,
};

pub const GET_CALLERS: RefsTool = RefsTool {
    name: "get_callers",
    description: "Who calls a function or method: line, the caller's id (file::name) and signature, most certain first. Use it instead of grepping for call sites.",
    table: "callers",
    query: crate::query::callers::callers,
};

impl Tool for RefsTool {
    fn name(&self) -> &'static str {
        self.name
    }

    fn description(&self) -> &'static str {
        self.description
    }

    fn schema(&self) -> serde_json::Value {
        schema(Value::Object(selector_props()), &[])
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let target = find_symbol(ctx.store.as_ref(), &selector(ctx.store.root(), &args)?)?;
        let found = (self.query)(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &target.id, &page)?;
        let files = unique_files(found.items.iter().map(|r| r.node.file.as_str()));
        Ok(ToolResult {
            blocks: vec![Block::Table(refs_table(self.table, &found.items))],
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
        let result = FIND_USAGES.run(&ctx, json!({"name": "Token"})).unwrap();
        let found = table(&result);
        assert_eq!((found.name.as_str(), found.rows.len()), ("usages", 2));
        assert_eq!(result.files, ["src/parser.rs"]);
        assert_eq!(FIND_USAGES.run(&ctx, json!({"id": "src/parser.rs::Token"})).unwrap(), result);
    }

    #[test]
    fn usages_a_file_settles_an_ambiguous_name() {
        let (_dir, ctx) = fixture_ctx();
        let result = FIND_USAGES.run(&ctx, json!({"name": "new", "file": "src/parser.rs"})).unwrap();
        assert!(table(&result).rows.iter().any(|r| r[3] == Cell::from("src/lib.rs::run")));
    }

    #[test]
    fn usages_explains_a_bad_selector() {
        let (_dir, ctx) = fixture_ctx();
        assert!(matches!(FIND_USAGES.run(&ctx, json!({"name": "no_such"})), Err(Error::NotFound(_))));
        assert!(matches!(FIND_USAGES.run(&ctx, json!({})), Err(Error::InvalidArgs(_))));
        assert!(matches!(FIND_USAGES.run(&ctx, json!({"name": "new"})), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn usages_pages_and_keeps_to_the_budget() {
        let (_dir, ctx) = fixture_ctx();
        let first = FIND_USAGES.run(&ctx, json!({"name": "Token", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        let second = FIND_USAGES.run(&ctx, json!({"name": "Token", "limit": 1, "cursor": "1"})).unwrap();
        assert_eq!(second.next_cursor, None);
        assert_eq!((table(&first).rows.len(), table(&second).rows.len()), (1, 1));
        assert_ne!(table(&first).rows, table(&second).rows);
        assert!(FIND_USAGES.run(&ctx, json!({"name": "Token", "max_tokens": 1})).unwrap().truncated);
    }

    #[test]
    fn lists_the_callers_of_a_name_or_id() {
        let (_dir, ctx) = fixture_ctx();
        let result = GET_CALLERS.run(&ctx, json!({"name": "helper"})).unwrap();
        let found = table(&result);
        assert_eq!(found.name, "callers");
        let columns: Vec<_> = found.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(columns, ["line", "kind", "confidence", "from", "signature"]);
        assert_eq!(found.rows.len(), 2);
        let row = found.rows.iter().find(|r| r[3] == Cell::from("src/lib.rs::Config::new")).unwrap();
        assert_eq!((&row[0], &row[4]), (&Cell::Int(14), &Cell::from("pub fn new(name: &str) -> Self")));
        assert_eq!(result.files, ["src/lib.rs", "src/parser.rs"]);
        assert_eq!(GET_CALLERS.run(&ctx, json!({"id": "src/util.rs::helper"})).unwrap(), result);
    }

    #[test]
    fn callers_a_file_settles_an_ambiguous_name() {
        let (_dir, ctx) = fixture_ctx();
        let result = GET_CALLERS.run(&ctx, json!({"name": "new", "file": "src/parser.rs"})).unwrap();
        assert!(table(&result).rows.iter().any(|r| r[3] == Cell::from("src/lib.rs::run")));
    }

    #[test]
    fn callers_explains_a_bad_selector() {
        let (_dir, ctx) = fixture_ctx();
        assert!(matches!(GET_CALLERS.run(&ctx, json!({"name": "no_such"})), Err(Error::NotFound(_))));
        assert!(matches!(GET_CALLERS.run(&ctx, json!({})), Err(Error::InvalidArgs(_))));
        assert!(matches!(GET_CALLERS.run(&ctx, json!({"name": "new"})), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn callers_pages_and_keeps_to_the_budget() {
        let (_dir, ctx) = fixture_ctx();
        let first = GET_CALLERS.run(&ctx, json!({"name": "helper", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        let second = GET_CALLERS.run(&ctx, json!({"name": "helper", "limit": 1, "cursor": "1"})).unwrap();
        assert_eq!(second.next_cursor, None);
        assert_eq!((table(&first).rows.len(), table(&second).rows.len()), (1, 1));
        assert_ne!(table(&first).rows, table(&second).rows);
        assert!(GET_CALLERS.run(&ctx, json!({"name": "helper", "max_tokens": 1})).unwrap().truncated);
    }
}
