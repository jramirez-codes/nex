//! `find_usages`: Every place a symbol is referenced.
//!
//! STUB: registered but not listed (`available` is false) until a later change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct FindUsages;

impl Tool for FindUsages {
    fn name(&self) -> &'static str {
        "find_usages"
    }

    fn description(&self) -> &'static str {
        "Every place a symbol is referenced."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"id": {"type": "string"}, "name": {"type": "string"}}), &[])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("find_usages"))
    }

    fn available(&self) -> bool {
        false
    }
}
