//! What tools return and how it is sent. A tool returns a [`ToolResult`]: typed tables and text
//! blocks, never pre-formatted strings, so any [`Encoder`] can render any tool and the savings
//! ledger counts the bytes actually sent.
//!
//! ```text
//! wire/
//!   mod.rs      ToolResult, Table, TextBlock, trait Encoder, the encoder registry
//!   json.rs     JSON
//!   compact.rs  NCX1, the compact tab-separated format, and its decoder
//! ```

pub mod compact;
pub mod json;

/// The type of a table column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColType {
    Str,
    Int,
    Float,
    Bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub ty: ColType,
}

/// One table cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl From<&str> for Cell {
    fn from(s: &str) -> Self {
        Cell::Str(s.to_string())
    }
}

impl From<String> for Cell {
    fn from(s: String) -> Self {
        Cell::Str(s)
    }
}

impl From<Option<String>> for Cell {
    fn from(s: Option<String>) -> Self {
        s.map_or(Cell::Null, Cell::Str)
    }
}

impl From<i64> for Cell {
    fn from(n: i64) -> Self {
        Cell::Int(n)
    }
}

impl From<u32> for Cell {
    fn from(n: u32) -> Self {
        Cell::Int(i64::from(n))
    }
}

impl From<usize> for Cell {
    fn from(n: usize) -> Self {
        Cell::Int(n as i64)
    }
}

/// f32 values (confidences) are rounded to 2 decimals: widened as is, 0.9 would print as 0.8999999761581055.
impl From<f32> for Cell {
    fn from(n: f32) -> Self {
        Cell::Float((f64::from(n) * 100.0).round() / 100.0)
    }
}

impl From<bool> for Cell {
    fn from(b: bool) -> Self {
        Cell::Bool(b)
    }
}

/// Rows of typed cells under named columns.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// What the rows are: `"symbols"`, `"files"`.
    pub name: String,
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Cell>>,
}

impl Table {
    pub fn new(name: &str, columns: &[(&str, ColType)]) -> Self {
        Table { name: name.to_string(), columns: columns.iter().map(|&(name, ty)| Column { name: name.to_string(), ty }).collect(), rows: Vec::new() }
    }

    /// Add a row; it must have one cell per column.
    pub fn push(&mut self, row: Vec<Cell>) {
        debug_assert_eq!(row.len(), self.columns.len(), "row width in table {}", self.name);
        self.rows.push(row);
    }
}

/// A run of text, such as a symbol's source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBlock {
    /// What it is: `"src/lib.rs:10-24 Parser::new"`.
    pub label: String,
    /// The language id, for code: `"rust"`.
    pub lang: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Table(Table),
    Text(TextBlock),
}

/// What a tool returns.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ToolResult {
    pub blocks: Vec<Block>,
    /// Pass back as `cursor` for the next page; `None` on the last.
    pub next_cursor: Option<String>,
    /// Something was cut to fit `limit` or `max_tokens`.
    pub truncated: bool,
    /// Repository-relative files this response stands in for (whose whole contents an agent
    /// would otherwise have read): what the savings ledger credits.
    pub files: Vec<String>,
}

/// Renders a [`ToolResult`] into the text sent to the agent.
pub trait Encoder: Send + Sync {
    /// The `format` argument that selects it: `"json"`.
    fn name(&self) -> &'static str;
    /// Render `result`, which the tool named `tool` returned.
    fn encode(&self, tool: &str, result: &ToolResult) -> String;
}

/// The format used when a call names none; `format: "json"` opts out.
pub const DEFAULT_FORMAT: &str = "compact";

/// Every encoder.
pub fn encoders() -> Vec<Box<dyn Encoder>> {
    vec![Box::new(json::JsonEncoder), Box::new(compact::CompactEncoder)]
}

/// The encoder for `format`, if there is one.
pub fn encoder(format: &str) -> Option<Box<dyn Encoder>> {
    encoders().into_iter().find(|e| e.name() == format)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f32_cells_are_rounded_to_two_decimals() {
        assert_eq!(Cell::from(0.9f32), Cell::Float(0.9));
        assert_eq!(Cell::from(0.4f32 / 3.0), Cell::Float(0.13));
        assert_eq!(Cell::from(1.0f32), Cell::Float(1.0));
        let mut table = Table::new("t", &[("confidence", ColType::Float)]);
        table.push(vec![0.9f32.into()]);
        let result = ToolResult { blocks: vec![Block::Table(table)], ..ToolResult::default() };
        let text = compact::CompactEncoder.encode("t", &result);
        assert!(text.contains("0.9") && !text.contains("0.89999"), "{text}");
    }
}
