//! The JSON encoder. The output is written by hand so that a row's keys stay in column order.

use crate::wire::{Block, Cell, Encoder, Table, TextBlock, ToolResult};

pub struct JsonEncoder;

impl Encoder for JsonEncoder {
    fn name(&self) -> &'static str {
        "json"
    }

    /// `{"blocks":[…],"next_cursor":"…","truncated":true}`, compact; the last two only when
    /// set. `files` is not sent.
    fn encode(&self, _tool: &str, result: &ToolResult) -> String {
        let mut out = String::from("{\"blocks\":[");
        for (i, block) in result.blocks.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            match block {
                Block::Table(t) => push_table(&mut out, t),
                Block::Text(t) => push_text(&mut out, t),
            }
        }
        out.push(']');
        if let Some(cursor) = &result.next_cursor {
            out.push_str(",\"next_cursor\":");
            push_str(&mut out, cursor);
        }
        if result.truncated {
            out.push_str(",\"truncated\":true");
        }
        out.push('}');
        out
    }
}

fn push_table(out: &mut String, table: &Table) {
    out.push_str("{\"type\":\"table\",\"name\":");
    push_str(out, &table.name);
    out.push_str(",\"rows\":[");
    for (i, row) in table.rows.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('{');
        for (j, (column, cell)) in table.columns.iter().zip(row).enumerate() {
            if j > 0 {
                out.push(',');
            }
            push_str(out, &column.name);
            out.push(':');
            push_cell(out, cell);
        }
        out.push('}');
    }
    out.push_str("]}");
}

fn push_text(out: &mut String, block: &TextBlock) {
    out.push_str("{\"type\":\"text\",\"label\":");
    push_str(out, &block.label);
    if let Some(lang) = &block.lang {
        out.push_str(",\"lang\":");
        push_str(out, lang);
    }
    out.push_str(",\"text\":");
    push_str(out, &block.text);
    out.push('}');
}

fn push_cell(out: &mut String, cell: &Cell) {
    match cell {
        Cell::Null => out.push_str("null"),
        Cell::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Cell::Int(n) => out.push_str(&n.to_string()),
        // serde_json writes a non-finite float as `null`.
        Cell::Float(f) => out.push_str(&serde_json::to_string(f).unwrap_or_else(|_| "null".to_string())),
        Cell::Str(s) => push_str(out, s),
    }
}

/// `s` as a quoted, escaped JSON string.
fn push_str(out: &mut String, s: &str) {
    // Serializing a `str` cannot fail.
    out.push_str(&serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::ColType;
    use serde_json::{Value, json};

    fn encode_table(table: Table) -> String {
        JsonEncoder.encode("t", &ToolResult { blocks: vec![Block::Table(table)], ..ToolResult::default() })
    }

    #[test]
    fn keeps_column_order() {
        let mut t = Table::new("t", &[("z", ColType::Int), ("a", ColType::Int)]);
        t.push(vec![1i64.into(), 2i64.into()]);
        t.push(vec![3i64.into(), 4i64.into()]);
        assert_eq!(encode_table(t), r#"{"blocks":[{"type":"table","name":"t","rows":[{"z":1,"a":2},{"z":3,"a":4}]}]}"#);
    }

    #[test]
    fn escapes_strings() {
        let nasty = "say \"hi\"\n\tback\\slash \u{1} é 日本 🦀";
        let mut t = Table::new(nasty, &[(nasty, ColType::Str)]);
        t.push(vec![nasty.into()]);
        let result = ToolResult {
            blocks: vec![Block::Table(t), Block::Text(TextBlock { label: nasty.into(), lang: Some(nasty.into()), text: nasty.into() })],
            next_cursor: Some(nasty.into()),
            ..ToolResult::default()
        };
        let v: Value = serde_json::from_str(&JsonEncoder.encode("t", &result)).unwrap();
        assert_eq!(v["blocks"][0]["name"], nasty);
        assert_eq!(v["blocks"][0]["rows"][0][nasty], nasty);
        for key in ["label", "lang", "text"] {
            assert_eq!(v["blocks"][1][key], nasty, "{key}");
        }
        assert_eq!(v["next_cursor"], nasty);
    }

    #[test]
    fn cell_types() {
        let cells = [
            Cell::Null,
            Cell::Bool(true),
            Cell::Bool(false),
            Cell::Int(i64::MIN),
            Cell::Float(1.5),
            Cell::Float(2.0),
            Cell::Float(f64::NAN),
            Cell::Float(f64::INFINITY),
        ];
        let names = ["a", "b", "c", "d", "e", "f", "g", "h"];
        let mut t = Table::new("t", &names.map(|n| (n, ColType::Str)));
        t.push(cells.to_vec());
        let v: Value = serde_json::from_str(&encode_table(t)).unwrap();
        assert_eq!(v["blocks"][0]["rows"][0], json!({"a": null, "b": true, "c": false, "d": i64::MIN, "e": 1.5, "f": 2.0, "g": null, "h": null}));
    }

    #[test]
    fn optional_fields() {
        let mut result = ToolResult { files: vec!["src/a.rs".into()], ..ToolResult::default() };
        assert_eq!(JsonEncoder.encode("t", &result), r#"{"blocks":[]}"#);
        result.next_cursor = Some("10".into());
        result.truncated = true;
        assert_eq!(JsonEncoder.encode("t", &result), r#"{"blocks":[],"next_cursor":"10","truncated":true}"#);
    }

    #[test]
    fn text_blocks() {
        let block = |lang: Option<&str>| Block::Text(TextBlock { label: "l".into(), lang: lang.map(Into::into), text: "x".into() });
        let result = ToolResult { blocks: vec![block(Some("rust")), block(None)], ..ToolResult::default() };
        assert_eq!(
            JsonEncoder.encode("t", &result),
            r#"{"blocks":[{"type":"text","label":"l","lang":"rust","text":"x"},{"type":"text","label":"l","text":"x"}]}"#
        );
    }

    #[test]
    fn a_table_without_rows() {
        let t = Table::new("t", &[("a", ColType::Str)]);
        assert_eq!(encode_table(t), r#"{"blocks":[{"type":"table","name":"t","rows":[]}]}"#);
    }
}
