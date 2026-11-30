//! `get_repo_outline`: The repository's indexed files: language, lines, symbol count and top-level symbols. Start here to find where things are.
//!
//! STUB: fails with `NotImplemented` until the tools change fills it in.

use serde_json::json;

use crate::ctx::Ctx;
use crate::tools::{Args, Tool, schema};
use crate::wire::ToolResult;
use crate::{Error, Result};

pub struct GetRepoOutline;

impl Tool for GetRepoOutline {
    fn name(&self) -> &'static str {
        "get_repo_outline"
    }

    fn description(&self) -> &'static str {
        "The repository's indexed files: language, lines, symbol count and top-level symbols. Start here to find where things are."
    }

    fn schema(&self) -> serde_json::Value {
        schema(json!({"prefix": {"type": "string", "description": "Only files whose path starts with this."}}), &[])
    }

    fn run(&self, _ctx: &Ctx, _args: Args) -> Result<ToolResult> {
        Err(Error::NotImplemented("get_repo_outline"))
    }
}
