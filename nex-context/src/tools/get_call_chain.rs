//! `get_call_chain`: What a function calls, transitively, to a depth.
//!
//! STUB: registered but not listed (`available` is false) until a later change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct GetCallChain;

impl Tool for GetCallChain {
    fn name(&self) -> &'static str {
        "get_call_chain"
    }

    fn description(&self) -> &'static str {
        "What a function calls, transitively, to a depth."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"id": {"type": "string"}, "name": {"type": "string"}, "depth": {"type": "integer", "minimum": 1}}), &[])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("get_call_chain"))
    }

    fn available(&self) -> bool {
        false
    }
}
