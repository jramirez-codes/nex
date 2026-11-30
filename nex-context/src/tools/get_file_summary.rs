//! `get_file_summary`: A file's symbols: kind, qualified name, lines, signature and doc comment, without bodies. Read this instead of the whole file.

use serde_json::json;

use crate::Result;
use crate::ctx::Ctx;
use crate::query::Page;
use crate::query::summary::summary;
use crate::tools::tables::symbols_table;
use crate::tools::{Args, Tool, req_str, schema};
use crate::wire::{Block, ToolResult};

pub struct GetFileSummary;

/// A `file` argument as the index spells paths: `/`-separated, without a leading `./`.
pub(crate) fn repo_path(file: &str) -> String {
    let file = file.replace('\\', "/");
    file.strip_prefix("./").unwrap_or(&file).to_string()
}

impl Tool for GetFileSummary {
    fn name(&self) -> &'static str {
        "get_file_summary"
    }

    fn description(&self) -> &'static str {
        "A file's symbols: kind, qualified name, lines, signature and doc comment, without bodies. Read this instead of the whole file."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"file": {"type": "string", "description": "Repository-relative path."}}), &["file"])
    }

    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult> {
        let page = Page::from_args(&args)?;
        let file = repo_path(&req_str(&args, "file")?);
        let found = summary(ctx.store.as_ref(), ctx.tokenizer.as_ref(), &file, &page)?;
        Ok(ToolResult {
            blocks: vec![Block::Table(symbols_table(&found.items))],
            next_cursor: found.next_cursor,
            truncated: found.truncated,
            files: vec![file],
        })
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
            };
            store.apply(&[FileIndex { file: Some(record), nodes, refs: vec![] }], &[]).unwrap();
        }
        (dir, Ctx::new(Box::new(store)))
    }

    #[test]
    fn returns_the_files_symbols() {
        let (_dir, ctx) = ctx();
        let result = GetFileSummary.run(&ctx, json!({"file": ".\\src\\a.rs"})).unwrap();
        let [Block::Table(table)] = result.blocks.as_slice() else { panic!("{result:?}") };
        assert_eq!(table.name, "symbols");
        assert_eq!(table.columns.len(), 7);
        let names: Vec<_> = table.rows.iter().map(|r| r[2].clone()).collect();
        assert_eq!(names, [Cell::from("Thing"), Cell::from("free")]);
        assert_eq!(result.files, ["src/a.rs"]);
        assert_eq!((result.next_cursor, result.truncated), (None, false));
        let first = GetFileSummary.run(&ctx, json!({"file": "./src/a.rs", "limit": 1})).unwrap();
        assert_eq!(first.next_cursor.as_deref(), Some("1"));
        assert!(GetFileSummary.run(&ctx, json!({"file": "src/a.rs", "max_tokens": 1})).unwrap().truncated);
    }

    #[test]
    fn needs_a_file() {
        let (_dir, ctx) = ctx();
        assert!(matches!(GetFileSummary.run(&ctx, json!({})), Err(crate::Error::InvalidArgs(_))));
        assert!(matches!(GetFileSummary.run(&ctx, json!({"file": "none.rs"})), Err(crate::Error::NotFound(_))));
    }
}
