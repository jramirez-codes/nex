//! `get_editing_context`: what you need to edit a symbol, in one call: its source, plus the
//! signatures (never the bodies) of its callers, its callees and the types it uses.

use std::collections::HashSet;

use serde_json::Value;

use crate::Result;
use crate::ctx::Ctx;
use crate::model::{Edge, EdgeKind, Node, NodeKind};
use crate::query::symbol_source::{SymbolSelector, SymbolSource, symbol_source};
use crate::query::{Budget, MAX_EDGES, Page, find_symbol};
use crate::store::Store;
use crate::tools::tables::{lines, unique_files};
use crate::tools::{Args, Tool, schema, selector, selector_props};
use crate::wire::{Block, ColType, Table, TextBlock, ToolResult};

pub struct GetEditingContext;

/// One row of the context table: how the node relates to the symbol, how sure the index is of
/// that, and the node.
type Neighbour = (&'static str, f32, Node);

/// Add one `relation` group to `out`: the node at the `end` of each edge that passes `keep`,
/// each node once, by confidence (highest first) and then id. Edges to missing nodes are skipped.
fn add_group(
    store: &dyn Store,
    out: &mut Vec<Neighbour>,
    relation: &'static str,
    mut edges: Vec<Edge>,
    end: fn(&Edge) -> &str,
    keep: fn(&Node) -> bool,
) -> Result<()> {
    edges.sort_by(|a, b| b.confidence.total_cmp(&a.confidence).then_with(|| end(a).cmp(end(b))));
    let mut seen = HashSet::new();
    for edge in &edges {
        if !seen.insert(end(edge)) {
            continue;
        }
        let Some(node) = store.node(end(edge))? else { continue };
        if keep(&node) {
            out.push((relation, edge.confidence, node));
        }
    }
    Ok(())
}

/// The callers of `node`, then its callees, then the types it references or implements.
fn neighbours(store: &dyn Store, node: &Node) -> Result<Vec<Neighbour>> {
    let mut out = Vec::new();
    let callers = store.edges_to(&node.id, Some(EdgeKind::Calls), MAX_EDGES)?;
    add_group(store, &mut out, "caller", callers, |e| &e.from, |_| true)?;
    let callees = store.edges_from(&node.id, Some(EdgeKind::Calls), MAX_EDGES)?;
    add_group(store, &mut out, "callee", callees, |e| &e.to, |_| true)?;
    let mut uses = store.edges_from(&node.id, None, MAX_EDGES)?;
    uses.retain(|e| matches!(e.kind, EdgeKind::References | EdgeKind::Implements));
    add_group(store, &mut out, "type", uses, |e| &e.to, is_type)?;
    Ok(out)
}

/// Whether `node` declares a type.
fn is_type(node: &Node) -> bool {
    use NodeKind::{Class, Enum, Interface, Struct, Trait, TypeAlias, Union};
    matches!(node.kind, Struct | Enum | Union | Trait | Interface | Class | TypeAlias)
}

impl Tool for GetEditingContext {
    fn name(&self) -> &'static str {
        "get_editing_context"
    }

    fn description(&self) -> &'static str {
        "Everything needed to edit one symbol, in one call: its source, plus the signatures of its callers, its callees and the types it uses. Use it before changing a function instead of reading its file and grepping for callers."
    }

    fn schema(&self) -> serde_json::Value {
        schema(Value::Object(selector_props()), &[])
    }

    /// The source comes with the first page only; later pages are rows alone.
    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let offset = page.offset()?;
        let node = find_symbol(ctx.store.as_ref(), &selector(ctx.store.root(), &args)?)?;
        let neighbours = neighbours(ctx.store.as_ref(), &node)?;
        // The rows report spans: files changed since indexing are refreshed first.
        crate::query::check_fresh(ctx.store.as_ref(), neighbours.iter().skip(offset).take(page.limit).map(|(_, _, n)| n.file.as_str()))?;
        let mut budget = Budget::new(ctx.tokenizer.as_ref(), page.max_tokens);
        let mut blocks = Vec::new();
        let mut truncated = false;
        if page.cursor.is_none() {
            let by_id = SymbolSelector { id: Some(node.id.clone()), ..Default::default() };
            let whole = Page { limit: 1, max_tokens: page.max_tokens, cursor: None };
            let found = symbol_source(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &by_id, &whole)?;
            if let Some(SymbolSource { source, truncated: cut_short, .. }) = found.items.into_iter().next() {
                // Source cut by `symbol_source` to the budget may still not fit (its note of the
                // lines left out costs a little): then the budget is spent and no rows follow.
                if !budget.take(&source) {
                    truncated = true;
                    budget = Budget::new(ctx.tokenizer.as_ref(), 0);
                }
                truncated |= cut_short;
                let cut = if cut_short { " (truncated)" } else { "" };
                blocks.push(Block::Text(TextBlock {
                    label: format!("{}:{} {}{cut}", node.file, lines(&node.span), node.qual_name),
                    lang: ctx.store.file(&node.file)?.map(|f| f.lang),
                    text: source,
                }));
            }
        }
        let mut rows: Vec<&Neighbour> = Vec::new();
        for neighbour in neighbours.iter().skip(offset).take(page.limit) {
            let (relation, _, n) = neighbour;
            if !budget.take(&format!("{relation} {} {}", n.id, n.signature)) {
                truncated = true;
                // Every cursor page makes progress.
                if page.cursor.is_some() && rows.is_empty() {
                    rows.push(neighbour);
                }
                break;
            }
            rows.push(neighbour);
        }
        let mut table = Table::new(
            "context",
            &[
                ("relation", ColType::Str),
                ("id", ColType::Str),
                ("kind", ColType::Str),
                ("file", ColType::Str),
                ("lines", ColType::Str),
                ("signature", ColType::Str),
                ("confidence", ColType::Float),
            ],
        );
        for (relation, confidence, n) in &rows {
            table.push(vec![
                (*relation).into(),
                n.id.as_str().into(),
                n.kind.as_str().into(),
                n.file.as_str().into(),
                lines(&n.span).into(),
                n.signature.as_str().into(),
                (*confidence).into(),
            ]);
        }
        blocks.push(Block::Table(table));
        let end = offset.saturating_add(rows.len());
        let next_cursor = (end < neighbours.len()).then(|| Page::cursor_at(end));
        let files = unique_files(std::iter::once(node.file.as_str()).chain(rows.iter().map(|(_, _, n)| n.file.as_str())));
        Ok(ToolResult { blocks, next_cursor, truncated, files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Error;
    use crate::query::test_support::{fixture_ctx, repo_ctx};
    use crate::wire::Cell;
    use serde_json::json;

    const PARSE: &str = "src/parser.rs::Parser::parse";

    fn run(ctx: &Ctx, args: Value) -> ToolResult {
        GetEditingContext.run(ctx, args).unwrap()
    }

    fn table(result: &ToolResult) -> &Table {
        let Some(Block::Table(table)) = result.blocks.last() else { panic!("{result:?}") };
        table
    }

    fn str_of(cell: &Cell) -> &str {
        let Cell::Str(s) = cell else { panic!("{cell:?}") };
        s
    }

    /// Each row's relation and id.
    fn related(result: &ToolResult) -> Vec<(&str, &str)> {
        table(result).rows.iter().map(|r| (str_of(&r[0]), str_of(&r[1]))).collect()
    }

    #[test]
    fn gives_the_source_then_signatures_of_the_neighbours() {
        let (_dir, ctx) = fixture_ctx();
        let result = run(&ctx, json!({"id": PARSE}));
        let [Block::Text(text), Block::Table(context)] = result.blocks.as_slice() else { panic!("{result:?}") };
        assert!(text.text.starts_with("pub fn parse(&self) -> Vec<Token>"), "{}", text.text);
        assert!(text.label.starts_with("src/parser.rs:21-24 Parser::parse"), "{}", text.label);
        assert_eq!(text.lang.as_deref(), Some("rust"));
        assert_eq!(context.name, "context");
        let columns: Vec<_> = context.columns.iter().map(|c| (c.name.as_str(), c.ty)).collect();
        let mut expected = ["relation", "id", "kind", "file", "lines", "signature", "confidence"].map(|c| (c, ColType::Str));
        expected[6].1 = ColType::Float;
        assert_eq!(columns, expected);
        let got = related(&result);
        for pair in [
            ("caller", "src/lib.rs::run"),
            ("caller", "src/parser.rs::Parser::next_token"),
            ("callee", "src/parser.rs::Parser::next_token"),
            ("callee", "src/util.rs::helper"),
            ("type", "src/parser.rs::Token"),
        ] {
            assert!(got.contains(&pair), "{pair:?} in {got:?}");
        }
        let rank = |relation: &str| ["caller", "callee", "type"].iter().position(|r| *r == relation).unwrap();
        assert!(got.windows(2).all(|w| rank(w[0].0) <= rank(w[1].0)), "{got:?}");
        for w in context.rows.windows(2).filter(|w| w[0][0] == w[1][0]) {
            let (Cell::Float(a), Cell::Float(b)) = (&w[0][6], &w[1][6]) else { panic!("{w:?}") };
            assert!(a >= b, "{w:?}");
        }
        assert!(!context.rows.iter().flatten().any(|c| matches!(c, Cell::Str(s) if s.contains("split_whitespace"))));
        assert_eq!(result.files[0], "src/parser.rs");
        for file in ["src/lib.rs", "src/util.rs"] {
            assert!(result.files.iter().any(|f| f == file), "{:?}", result.files);
        }
        assert_eq!((result.next_cursor.as_deref(), result.truncated), (None, false));
    }

    #[test]
    fn finds_by_name() {
        let (_dir, ctx) = fixture_ctx();
        let result = run(&ctx, json!({"name": "helper"}));
        let got = related(&result);
        for pair in [("caller", "src/lib.rs::Config::new"), ("caller", PARSE), ("callee", "src/util.rs::square")] {
            assert!(got.contains(&pair), "{pair:?} in {got:?}");
        }
    }

    #[test]
    fn a_symbol_without_neighbours_has_an_empty_table() {
        let (_dir, ctx) = repo_ctx(&[("src/lib.rs", "pub fn alone() {}\n")]);
        let result = run(&ctx, json!({"name": "alone"}));
        assert_eq!(result.blocks.len(), 2);
        assert!(table(&result).rows.is_empty());
        assert_eq!(result.files, ["src/lib.rs"]);
        assert_eq!((result.next_cursor, result.truncated), (None, false));
    }

    #[test]
    fn explains_what_it_cannot_select() {
        let (_dir, ctx) = fixture_ctx();
        let err = |args: Value| GetEditingContext.run(&ctx, args);
        assert!(matches!(err(json!({"name": "nope"})), Err(Error::NotFound(_))));
        assert!(matches!(err(json!({"name": "new"})), Err(Error::InvalidArgs(_))));
        assert!(matches!(err(json!({})), Err(Error::InvalidArgs(_))));
        assert!(matches!(err(json!({"id": PARSE, "cursor": "x"})), Err(Error::InvalidArgs(_))));
    }

    #[test]
    fn pages_without_repeating_the_source() {
        let (_dir, ctx) = fixture_ctx();
        let all = run(&ctx, json!({"id": PARSE}));
        let first = run(&ctx, json!({"id": PARSE, "limit": 2}));
        assert_eq!(first.blocks.len(), 2);
        assert_eq!(table(&first).rows.len(), 2);
        assert_eq!(first.next_cursor.as_deref(), Some("2"));
        let rest = run(&ctx, json!({"id": PARSE, "cursor": "2"}));
        assert_eq!(rest.blocks.len(), 1);
        assert_eq!(rest.next_cursor, None);
        let joined = [table(&first).rows.clone(), table(&rest).rows.clone()].concat();
        assert_eq!(joined, table(&all).rows);
    }

    #[test]
    fn keeps_to_the_token_budget() {
        let (_dir, ctx) = fixture_ctx();
        let first = run(&ctx, json!({"id": PARSE, "max_tokens": 5}));
        let Some(Block::Text(text)) = first.blocks.first() else { panic!("{first:?}") };
        assert!(text.label.ends_with(" (truncated)"), "{}", text.label);
        assert!(first.truncated);
        assert_eq!(first.next_cursor.as_deref(), Some("0"));
        // The source spent the whole budget: no rows ride along past it.
        assert!(table(&first).rows.is_empty());
        // A cursor page gives at least one row, however small the budget.
        let next = run(&ctx, json!({"id": PARSE, "max_tokens": 1, "cursor": first.next_cursor}));
        assert_eq!(table(&next).rows.len(), 1);
        assert!(next.truncated);
    }

    #[test]
    fn is_available() {
        assert!(GetEditingContext.available());
    }
}
