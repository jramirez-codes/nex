//! The tables tools share, so every tool that returns symbols returns the same columns.

use crate::model::{Node, Span};
use crate::query::Ref;
use crate::wire::{ColType, Table};

/// `10-24`: a span's lines.
pub fn lines(span: &Span) -> String {
    format!("{}-{}", span.start_line, span.end_line)
}

/// The symbols table every symbol-returning tool uses: columns
/// id (Str), kind (Str), qual_name (Str), file (Str), lines (Str), signature (Str), doc (Str, Null when none).
pub fn symbols_table(nodes: &[Node]) -> Table {
    let mut table = Table::new(
        "symbols",
        &[
            ("id", ColType::Str),
            ("kind", ColType::Str),
            ("qual_name", ColType::Str),
            ("file", ColType::Str),
            ("lines", ColType::Str),
            ("signature", ColType::Str),
            ("doc", ColType::Str),
        ],
    );
    for n in nodes {
        table.push(vec![
            n.id.as_str().into(),
            n.kind.as_str().into(),
            n.qual_name.as_str().into(),
            n.file.as_str().into(),
            lines(&n.span).into(),
            n.signature.as_str().into(),
            n.doc.clone().into(),
        ]);
    }
    table
}

/// The references table `find_usages` and `get_callers` return, one row per [`Ref`]: columns
/// file (Str), line (Int), kind (Str: the edge kind), confidence (Float), from (Str: the id of the
/// symbol the reference sits in), signature (Str: that symbol's one-line signature).
pub fn refs_table(name: &str, refs: &[Ref]) -> Table {
    let mut table = Table::new(
        name,
        &[
            ("file", ColType::Str),
            ("line", ColType::Int),
            ("kind", ColType::Str),
            ("confidence", ColType::Float),
            ("from", ColType::Str),
            ("signature", ColType::Str),
        ],
    );
    for r in refs {
        table.push(vec![
            r.node.file.as_str().into(),
            r.line.into(),
            r.edge.kind.as_str().into(),
            r.edge.confidence.into(),
            r.node.id.as_str().into(),
            r.node.signature.as_str().into(),
        ]);
    }
    table
}

/// `files` without repeats, in first-seen order: a `ToolResult::files`.
pub fn unique_files<'a>(files: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in files {
        if !out.iter().any(|o| o == f) {
            out.push(f.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NodeKind;
    use crate::wire::Cell;

    #[test]
    fn formats_lines() {
        assert_eq!(lines(&Span { start_line: 10, end_line: 24, start_byte: 0, end_byte: 0 }), "10-24");
    }

    #[test]
    fn symbols_have_the_shared_columns() {
        let node = Node {
            id: "src/a.rs::free".into(),
            kind: NodeKind::Function,
            name: "free".into(),
            qual_name: "free".into(),
            file: "src/a.rs".into(),
            span: Span { start_line: 7, end_line: 7, start_byte: 0, end_byte: 1 },
            signature: "pub fn free() -> u32".into(),
            doc: None,
        };
        let table = symbols_table(&[node]);
        assert_eq!(table.name, "symbols");
        let columns: Vec<_> = table.columns.iter().map(|c| (c.name.as_str(), c.ty)).collect();
        let expected = ["id", "kind", "qual_name", "file", "lines", "signature", "doc"].map(|c| (c, ColType::Str));
        assert_eq!(columns, expected);
        let row: Vec<Cell> = vec![
            "src/a.rs::free".into(),
            "function".into(),
            "free".into(),
            "src/a.rs".into(),
            "7-7".into(),
            "pub fn free() -> u32".into(),
            Cell::Null,
        ];
        assert_eq!(table.rows, [row]);
    }

    #[test]
    fn refs_have_their_columns_and_files_dedupe() {
        use crate::model::{Edge, EdgeKind};
        let node = Node {
            id: "src/a.rs::f".into(),
            kind: NodeKind::Function,
            name: "f".into(),
            qual_name: "f".into(),
            file: "src/a.rs".into(),
            span: Span::default(),
            signature: "fn f()".into(),
            doc: None,
        };
        let edge = Edge { kind: EdgeKind::Calls, from: node.id.clone(), to: "src/b.rs::g".into(), confidence: 0.5 };
        let table = refs_table("callers", &[Ref { edge, node, line: 3 }]);
        assert_eq!(table.name, "callers");
        let row: Vec<Cell> = vec!["src/a.rs".into(), Cell::Int(3), "calls".into(), Cell::Float(0.5), "src/a.rs::f".into(), "fn f()".into()];
        assert_eq!(table.rows, [row]);
        assert_eq!(unique_files(["b", "a", "b"]), ["b", "a"]);
    }
}
