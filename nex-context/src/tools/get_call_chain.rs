//! `get_call_chain`: The call graph around a symbol as an edge table: what it calls, or what calls it, transitively to a depth.

use serde_json::{Value, json};

use crate::ctx::Ctx;
use crate::query::call_chain::{DEFAULT_DEPTH, Direction, call_chain};
use crate::query::{Page, find_symbol};
use crate::tools::tables::{lines, unique_files};
use crate::tools::{Args, Tool, opt_str, opt_usize, schema, selector, selector_props};
use crate::wire::{Block, ColType, Table, ToolResult};
use crate::{Error, Result};

pub struct GetCallChain;

impl Tool for GetCallChain {
    fn name(&self) -> &'static str {
        "get_call_chain"
    }

    fn description(&self) -> &'static str {
        "The call graph around a symbol as an edge table: what it calls (or, with direction callers, what calls it), transitively to a depth (default 3, max 6), cycles marked. Use it to trace a flow instead of opening file after file."
    }

    fn schema(&self) -> Value {
        let mut props = selector_props();
        props.insert(
            "direction".into(),
            json!({"type": "string", "enum": ["callees", "callers"], "description": "callees (default): what it calls; callers: what calls it."}),
        );
        props.insert("depth".into(), json!({"type": "integer", "minimum": 1, "maximum": 6, "description": "How many levels (default 3)."}));
        schema(Value::Object(props), &[])
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let start = find_symbol(ctx.store.as_ref(), &selector(ctx.store.root(), &args)?)?;
        let direction = match opt_str(&args, "direction")? {
            None => Direction::Callees,
            Some(d) => Direction::parse(&d).ok_or_else(|| Error::InvalidArgs(format!("direction must be callees or callers, not {d:?}")))?,
        };
        let depth = opt_usize(&args, "depth")?.unwrap_or(DEFAULT_DEPTH);
        let found = call_chain(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &start.id, direction, depth, &page)?;
        let mut table = Table::new(
            "call_chain",
            &[
                ("depth", ColType::Int),
                ("from", ColType::Str),
                ("to", ColType::Str),
                ("confidence", ColType::Float),
                ("revisit", ColType::Bool),
                ("file", ColType::Str),
                ("lines", ColType::Str),
                ("signature", ColType::Str),
            ],
        );
        for step in &found.items {
            table.push(vec![
                step.depth.into(),
                step.edge.from.as_str().into(),
                step.edge.to.as_str().into(),
                step.edge.confidence.into(),
                step.revisit.into(),
                step.node.file.as_str().into(),
                lines(&step.node.span).into(),
                step.node.signature.as_str().into(),
            ]);
        }
        let files = unique_files(std::iter::once(start.file.as_str()).chain(found.items.iter().map(|s| s.node.file.as_str())));
        Ok(ToolResult { blocks: vec![Block::Table(table)], next_cursor: found.next_cursor, truncated: found.truncated, files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::test_support::fixture_ctx;
    use crate::wire::Cell;

    fn table(result: &ToolResult) -> &Table {
        let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
        table
    }

    #[test]
    fn returns_an_edge_table() {
        let (_dir, ctx) = fixture_ctx();
        let result = GetCallChain.run(&ctx, json!({"name": "run"})).unwrap();
        let table = table(&result);
        assert_eq!(table.name, "call_chain");
        let columns: Vec<_> = table.columns.iter().map(|c| (c.name.as_str(), c.ty)).collect();
        assert_eq!(
            columns,
            [
                ("depth", ColType::Int),
                ("from", ColType::Str),
                ("to", ColType::Str),
                ("confidence", ColType::Float),
                ("revisit", ColType::Bool),
                ("file", ColType::Str),
                ("lines", ColType::Str),
                ("signature", ColType::Str),
            ]
        );
        assert!(!table.rows.is_empty());
        assert_eq!(result.files[0], "src/lib.rs");
        assert!(GetCallChain.available());
    }

    #[test]
    fn follows_callers_to_a_depth() {
        let (_dir, ctx) = fixture_ctx();
        let result = GetCallChain.run(&ctx, json!({"name": "helper", "direction": "callers", "depth": 1})).unwrap();
        let rows = &table(&result).rows;
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r[0] == Cell::Int(1)));
    }

    #[test]
    fn rejects_bad_arguments() {
        let (_dir, ctx) = fixture_ctx();
        for args in [json!({"name": "run", "direction": "up"}), json!({"name": "run", "depth": 0}), json!({"name": "new"})] {
            assert!(matches!(GetCallChain.run(&ctx, args.clone()), Err(Error::InvalidArgs(_))), "{args}");
        }
        assert!(matches!(GetCallChain.run(&ctx, json!({"name": "nope"})), Err(Error::NotFound(_))));
    }

    #[test]
    fn pages() {
        let (_dir, ctx) = fixture_ctx();
        let first = GetCallChain.run(&ctx, json!({"name": "run", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        assert!(GetCallChain.run(&ctx, json!({"name": "run", "max_tokens": 1})).unwrap().truncated);
    }
}
