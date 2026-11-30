//! `get_symbol_source`: The source code of one symbol (function, type, method), by id or name. Read this instead of the whole file.
//!
//! STUB: fails with `NotImplemented` until the tools change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct GetSymbolSource;

impl Tool for GetSymbolSource {
    fn name(&self) -> &'static str {
        "get_symbol_source"
    }

    fn description(&self) -> &'static str {
        "The source code of one symbol (function, type, method), by id or name. Read this instead of the whole file."
    }

    fn schema(&self) -> serde_json::Value {
        schema(
            json!({
                "id": {"type": "string", "description": "A node id from another tool."},
                "name": {"type": "string", "description": "A bare or qualified name: new, Parser::new."},
                "file": {"type": "string", "description": "Only symbols in this repository-relative file."}
            }),
            &[],
        )
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("get_symbol_source"))
    }
}
