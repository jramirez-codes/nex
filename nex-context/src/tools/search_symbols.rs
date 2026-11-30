//! `search_symbols`: Symbols whose name matches a pattern, with where they are and their signatures.
//!
//! STUB: registered but not listed (`available` is false) until a later change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct SearchSymbols;

impl Tool for SearchSymbols {
    fn name(&self) -> &'static str {
        "search_symbols"
    }

    fn description(&self) -> &'static str {
        "Symbols whose name matches a pattern, with where they are and their signatures."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"pattern": {"type": "string"}, "kind": {"type": "string"}}), &["pattern"])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("search_symbols"))
    }

    fn available(&self) -> bool {
        false
    }
}
