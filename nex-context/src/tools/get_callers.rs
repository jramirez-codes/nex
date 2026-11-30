//! `get_callers`: The functions that call a symbol.
//!
//! STUB: registered but not listed (`available` is false) until a later change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct GetCallers;

impl Tool for GetCallers {
    fn name(&self) -> &'static str {
        "get_callers"
    }

    fn description(&self) -> &'static str {
        "The functions that call a symbol."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"id": {"type": "string"}, "name": {"type": "string"}}), &[])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("get_callers"))
    }

    fn available(&self) -> bool {
        false
    }
}
