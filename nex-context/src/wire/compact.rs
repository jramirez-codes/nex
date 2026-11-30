//! The compact encoder: tab-separated rows under a header, for fewer tokens than JSON.
//!
//! STUB: registered, but encodes as JSON until a later change writes the format.

use crate::wire::json::JsonEncoder;
use crate::wire::{Encoder, ToolResult};

pub struct CompactEncoder;

impl Encoder for CompactEncoder {
    fn name(&self) -> &'static str {
        "compact"
    }

    fn encode(&self, result: &ToolResult) -> String {
        JsonEncoder.encode(result)
    }
}
