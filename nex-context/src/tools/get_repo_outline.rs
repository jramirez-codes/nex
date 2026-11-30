//! `get_repo_outline`: The repository's indexed files: language, lines, symbol count and top-level symbols, paged. Start here to find where things are instead of listing and opening files.

use serde_json::json;

use crate::Result;
use crate::ctx::Ctx;
use crate::query::Page;
use crate::query::outline::outline;
use crate::tools::{Args, Tool, opt_str, schema};
use crate::wire::{Block, ColType, Table, ToolResult};

pub struct GetRepoOutline;

impl Tool for GetRepoOutline {
    fn name(&self) -> &'static str {
        "get_repo_outline"
    }

    fn description(&self) -> &'static str {
        "The repository's indexed files: language, lines, symbol count and top-level symbols, paged. Start here to find where things are instead of listing and opening files."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"prefix": {"type": "string", "description": "Only files whose path starts with this."}}), &[])
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let prefix = opt_str(&args, "prefix")?;
        let found = outline(ctx.store.as_ref(), ctx.tokenizer.as_ref(), prefix.as_deref(), &page)?;
        let mut table = Table::new(
            "files",
            &[("path", ColType::Str), ("lang", ColType::Str), ("lines", ColType::Int), ("symbols", ColType::Int), ("top_level", ColType::Str)],
        );
        for entry in found.items {
            let top_level = entry.top_level.join(", ");
            table.push(vec![entry.file.path.into(), entry.file.lang.into(), entry.file.lines.into(), entry.symbols.into(), top_level.into()]);
        }
        Ok(ToolResult { blocks: vec![Block::Table(table)], next_cursor: found.next_cursor, truncated: found.truncated, files: vec![] })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FileIndex, FileRecord, Node, NodeKind, Span};
    use crate::store::{SnapshotStore, Store};
    use crate::wire::{Block, Cell};

    const A: &str = "pub struct Thing;\npub fn free() -> u32 { 2 }\n";
    const B: &str = "pub fn free() {}\n";

    fn node(file: &str, src: &str, kind: NodeKind, name: &str, text: &str) -> Node {
        let from = src.find(text).unwrap();
        let line = src[..from].matches('\n').count() as u32 + 1;
        Node {
            id: format!("{file}::{name}"),
            kind,
            name: name.into(),
            qual_name: name.into(),
            file: file.into(),
            span: Span { start_line: line, end_line: line, start_byte: from as u32, end_byte: (from + text.len()) as u32 },
            signature: text.into(),
            doc: None,
        }
    }

    fn ctx() -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap();
        let mut store = SnapshotStore::open_in_memory(dir.path()).unwrap();
        let a = vec![
            node("src/a.rs", A, NodeKind::Struct, "Thing", "pub struct Thing;"),
            node("src/a.rs", A, NodeKind::Function, "free", "pub fn free() -> u32 { 2 }"),
        ];
        let b = vec![node("lib/b.rs", B, NodeKind::Function, "free", "pub fn free() {}")];
        for (path, src, nodes) in [("src/a.rs", A, a), ("lib/b.rs", B, b)] {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, src).unwrap();
            let record = FileRecord {
                path: path.into(),
                lang: "rust".into(),
                hash: crate::index::extract::content_hash(src.as_bytes()),
                extractor: String::new(),
                bytes: src.len() as u64,
                lines: src.lines().count() as u32,
                tokens: 0,
            };
            store.apply(&[FileIndex { file: Some(record), nodes, refs: vec![] }], &[]).unwrap();
        }
        (dir, Ctx::new(Box::new(store)))
    }

    #[test]
    fn returns_the_files_table() {
        let (_dir, ctx) = ctx();
        let result = GetRepoOutline.run(&ctx, json!({})).unwrap();
        let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
        assert_eq!(table.name, "files");
        let columns: Vec<_> = table.columns.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(columns, ["path", "lang", "lines", "symbols", "top_level"]);
        let row: Vec<Cell> = vec!["src/a.rs".into(), "rust".into(), Cell::Int(2), Cell::Int(2), "Thing, free".into()];
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[1], row);
        assert!(result.files.is_empty());
        assert_eq!((result.next_cursor, result.truncated), (None, false));
    }

    #[test]
    fn takes_a_prefix_and_pages() {
        let (_dir, ctx) = ctx();
        let result = GetRepoOutline.run(&ctx, json!({"limit": 1})).unwrap();
        assert_eq!(result.next_cursor.as_deref(), Some("1:lib/b.rs"));
        let result = GetRepoOutline.run(&ctx, json!({"prefix": "src/"})).unwrap();
        let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
        assert_eq!(table.rows.len(), 1);
        assert_eq!(table.rows[0][0], Cell::from("src/a.rs"));
        assert!(GetRepoOutline.run(&ctx, json!({"max_tokens": 1})).unwrap().truncated);
        assert!(matches!(GetRepoOutline.run(&ctx, json!({"prefix": 1})), Err(crate::Error::InvalidArgs(_))));
    }

    #[test]
    fn cursor_round_trip() {
        let (_dir, ctx) = ctx();
        let call = |args| {
            let result = GetRepoOutline.run(&ctx, args).unwrap();
            let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
            (table.rows.iter().map(|r| r[0].clone()).collect::<Vec<_>>(), result.next_cursor)
        };
        let (all, _) = call(json!({}));
        let (mut paged, mut cursor) = call(json!({"limit": 1}));
        while let Some(at) = cursor {
            assert!(paged.len() < all.len(), "the cursor does not advance: {at}");
            let (rows, next) = call(json!({"limit": 1, "cursor": at}));
            paged.extend(rows);
            cursor = next;
        }
        assert_eq!(paged, all);
    }
}
