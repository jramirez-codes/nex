//! `get_symbol_source`: The source code of one symbol (function, type, method), by id or name. Read this instead of the whole file.

use serde_json::json;

use crate::Result;
use crate::ctx::Ctx;
use crate::query::Page;
use crate::query::symbol_source::{SymbolSelector, SymbolSource, symbol_source};
use crate::tools::tables::lines;
use crate::tools::{Args, Tool, opt_str, repo_path, schema};
use crate::wire::{Block, TextBlock, ToolResult};

pub struct GetSymbolSource;

impl Tool for GetSymbolSource {
    fn name(&self) -> &'static str {
        "get_symbol_source"
    }

    fn description(&self) -> &'static str {
        "The source code of one symbol (function, type, method), by id or name. Read this instead of the whole file."
    }

    fn schema(&self) -> serde_json::Value {
        schema(
            json!({
                "id": {"type": "string", "description": "A node id from another tool."},
                "name": {"type": "string", "description": "A bare or qualified name: new, Parser::new."},
                "file": {"type": "string", "description": "Only symbols in this repository-relative file."}
            }),
            &[],
        )
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let selector = SymbolSelector {
            id: opt_str(&args, "id")?,
            name: opt_str(&args, "name")?,
            file: opt_str(&args, "file")?.map(|f| repo_path(ctx.store.root(), &f)).transpose()?,
        };
        let found = symbol_source(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &selector, &page)?;
        let mut blocks = Vec::new();
        let mut files: Vec<String> = Vec::new();
        for SymbolSource { node, source, truncated } in found.items {
            let cut = if truncated { " (truncated)" } else { "" };
            blocks.push(Block::Text(TextBlock {
                label: format!("{}:{} {}{cut}", node.file, lines(&node.span), node.qual_name),
                lang: ctx.store.file(&node.file)?.map(|f| f.lang),
                text: source,
            }));
            if !files.contains(&node.file) {
                files.push(node.file);
            }
        }
        Ok(ToolResult { blocks, next_cursor: found.next_cursor, truncated: found.truncated, files })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FileIndex, FileRecord, Node, NodeKind, Span};
    use crate::store::{SnapshotStore, Store};
    use crate::wire::Block;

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
    fn returns_a_text_block_per_match() {
        let (_dir, ctx) = ctx();
        let result = GetSymbolSource.run(&ctx, json!({"name": "free"})).unwrap();
        let block = |label: &str, text: &str| Block::Text(TextBlock { label: label.into(), lang: Some("rust".into()), text: text.into() });
        assert_eq!(result.blocks, [block("lib/b.rs:1-1 free", "pub fn free() {}"), block("src/a.rs:2-2 free", "pub fn free() -> u32 { 2 }")]);
        assert_eq!(result.files, ["lib/b.rs", "src/a.rs"]);
        assert_eq!((result.next_cursor, result.truncated), (None, false));
    }

    #[test]
    fn selects_pages_and_marks_cuts() {
        let (_dir, ctx) = ctx();
        let one = GetSymbolSource.run(&ctx, json!({"name": "free", "file": "./src/a.rs"})).unwrap();
        assert_eq!(one.files, ["src/a.rs"]);
        assert_eq!(one.blocks.len(), 1);
        let first = GetSymbolSource.run(&ctx, json!({"name": "free", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        let cut = GetSymbolSource.run(&ctx, json!({"id": "src/a.rs::free", "max_tokens": 1})).unwrap();
        let [Block::Text(text)] = cut.blocks.as_slice() else { panic!("{cut:?}") };
        assert_eq!(text.label, "src/a.rs:2-2 free (truncated)");
        assert!(cut.truncated);
        assert!(matches!(GetSymbolSource.run(&ctx, json!({})), Err(crate::Error::InvalidArgs(_))));
        assert!(matches!(GetSymbolSource.run(&ctx, json!({"name": 1})), Err(crate::Error::InvalidArgs(_))));
    }
}
