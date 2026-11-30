//! NCX1, the compact encoder: each table a header line and tab-separated rows, each text block
//! a header line and its raw text. See `nex-context/docs/wire-format.md`.
//!
//! STUB: registered, but encodes as JSON until a later part writes the format.

use crate::wire::json::JsonEncoder;
use crate::wire::{Encoder, ToolResult};

pub struct CompactEncoder;

impl Encoder for CompactEncoder {
    fn name(&self) -> &'static str {
        "compact"
    }

    fn encode(&self, tool: &str, result: &ToolResult) -> String {
        JsonEncoder.encode(tool, result)
    }
}

/// Parse NCX1 text back into the tool name and the result it encodes (`files`, which is not
/// sent, comes back empty). Err says what is malformed and where.
pub fn decode(text: &str) -> Result<(String, ToolResult), String> {
    let _ = text;
    Err("not implemented yet".to_string())
}
