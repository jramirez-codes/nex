//! `get_editing_context`: What you need to edit a symbol: its source, its signature-level neighbours and its callers.
//!
//! STUB: registered but not listed (`available` is false) until a later change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct GetEditingContext;

impl Tool for GetEditingContext {
    fn name(&self) -> &'static str {
        "get_editing_context"
    }

    fn description(&self) -> &'static str {
        "What you need to edit a symbol: its source, its signature-level neighbours and its callers."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"id": {"type": "string"}, "name": {"type": "string"}}), &[])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("get_editing_context"))
    }

    fn available(&self) -> bool {
        false
    }
}
