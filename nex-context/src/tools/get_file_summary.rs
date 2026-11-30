//! `get_file_summary`: A file's symbols: kind, qualified name, lines, signature and doc comment, without bodies. Read this instead of the whole file.
//!
//! STUB: fails with `NotImplemented` until the tools change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct GetFileSummary;

impl Tool for GetFileSummary {
    fn name(&self) -> &'static str {
        "get_file_summary"
    }

    fn description(&self) -> &'static str {
        "A file's symbols: kind, qualified name, lines, signature and doc comment, without bodies. Read this instead of the whole file."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"file": {"type": "string", "description": "Repository-relative path."}}), &["file"])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("get_file_summary"))
    }
}
