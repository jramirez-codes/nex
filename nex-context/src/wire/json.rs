//! The JSON encoder.

use crate::wire::{Encoder, ToolResult};

pub struct JsonEncoder;

impl Encoder for JsonEncoder {
    fn name(&self) -> &'static str {
        "json"
    }

    /// STUB: returns `{}` until the MCP change fills it in.
    fn encode(&self, _result: &ToolResult) -> String {
        "{}".to_string()
    }
}
