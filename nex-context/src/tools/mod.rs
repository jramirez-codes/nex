//! The MCP tools: trait [`Tool`], one file per tool, and the [`registry`].
//!
//! ```text
//! tools/
//!   mod.rs                  trait Tool, Args, the shared schema and argument helpers
//!   registry.rs             Registry: every tool, by name
//!   tables.rs               the tables tools share (a page of symbols, …)
//!   get_file_summary.rs     a file's signatures and docs, no bodies
//!   get_symbol_source.rs    one symbol's source
//!   get_repo_outline.rs     the files and their top-level symbols
//!   search_symbols.rs       symbols by name                       (stub)
//!   find_usages.rs          every reference to a symbol           (stub)
//!   get_callers.rs          who calls a symbol                    (stub)
//!   get_call_chain.rs       what a symbol calls, transitively     (stub)
//!   get_editing_context.rs  what you need to edit a symbol        (stub)
//! ```
//!
//! Every tool takes `limit`, `max_tokens` and `cursor` (see [`Page`](crate::query::Page)) and
//! `format` (an [`Encoder`](crate::wire::Encoder) name, applied by the dispatcher).

pub mod find_usages;
pub mod get_call_chain;
pub mod get_callers;
pub mod get_editing_context;
pub mod get_file_summary;
pub mod get_repo_outline;
pub mod get_symbol_source;
pub mod registry;
pub mod search_symbols;
pub mod tables;

use serde_json::{Map, Value, json};

use crate::ctx::Ctx;
use crate::query::symbol_source::SymbolSelector;
use crate::tools::get_file_summary::repo_path;
use crate::wire::ToolResult;
use crate::{Error, Result};

/// A tool call's arguments: the JSON object from `tools/call`.
pub type Args = Value;

/// One MCP tool.
pub trait Tool: Send + Sync {
    /// Its MCP name: `"get_symbol_source"`.
    fn name(&self) -> &'static str;
    /// One or two sentences for the agent: what it returns and when to use it.
    fn description(&self) -> &'static str;
    /// The JSON Schema of its arguments (build it with [`schema`]).
    fn schema(&self) -> Value;
    fn run(&self, ctx: &Ctx, args: Args) -> Result<ToolResult>;

    /// Whether it is implemented yet. `tools/list` leaves out tools that aren't.
    fn available(&self) -> bool {
        true
    }
}

/// An arguments schema: `properties` (an object of the tool's own properties) plus the shared
/// `limit`, `max_tokens`, `cursor` and `format`, with `required` naming the required ones.
pub fn schema(properties: Value, required: &[&str]) -> Value {
    let mut props = match properties {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    props.insert("limit".into(), json!({"type": "integer", "minimum": 1, "description": "At most this many rows."}));
    props.insert("max_tokens".into(), json!({"type": "integer", "minimum": 1, "description": "A token budget for the response."}));
    props.insert("cursor".into(), json!({"type": "string", "description": "next_cursor from the previous page."}));
    props.insert("format".into(), json!({"type": "string", "enum": ["json", "compact"], "description": "Response encoding."}));
    json!({"type": "object", "properties": props, "required": required})
}

/// String argument `key`, if present. A non-string value is an `InvalidArgs` error.
pub fn opt_str(args: &Args, key: &str) -> Result<Option<String>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(Error::InvalidArgs(format!("{key} must be a string"))),
    }
}

/// String argument `key`; missing is an `InvalidArgs` error.
pub fn req_str(args: &Args, key: &str) -> Result<String> {
    opt_str(args, key)?.ok_or_else(|| Error::InvalidArgs(format!("{key} is required")))
}

/// Integer argument `key`, if present. Anything but a non-negative integer is an
/// `InvalidArgs` error.
pub fn opt_usize(args: &Args, key: &str) -> Result<Option<usize>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().map(|n| Some(n as usize)).ok_or_else(|| Error::InvalidArgs(format!("{key} must be a non-negative integer"))),
    }
}

/// The schema properties naming one symbol: `id`, `name` and `file` (see [`selector`]). Merge
/// them into a tool's own properties.
pub fn selector_props() -> Map<String, Value> {
    let props = json!({
        "id": {"type": "string", "description": "A node id from another tool."},
        "name": {"type": "string", "description": "A bare or qualified name: new, Parser::new."},
        "file": {"type": "string", "description": "Only symbols in this repository-relative file."}
    });
    match props {
        Value::Object(m) => m,
        _ => Map::new(),
    }
}

/// The symbol selector in `args`: `id`, `name` and `file` (as the index spells paths). Resolve
/// it with [`find_symbol`](crate::query::find_symbol).
pub fn selector(args: &Args) -> Result<SymbolSelector> {
    Ok(SymbolSelector { id: opt_str(args, "id")?, name: opt_str(args, "name")?, file: opt_str(args, "file")?.map(|f| repo_path(&f)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_adds_the_shared_properties() {
        let s = schema(json!({"file": {"type": "string"}}), &["file"]);
        for key in ["file", "limit", "max_tokens", "cursor", "format"] {
            assert!(s["properties"].get(key).is_some(), "{key}");
        }
        assert_eq!(s["required"], json!(["file"]));
    }

    #[test]
    fn string_arguments() {
        let args = json!({"a": "x", "n": 1});
        assert_eq!(opt_str(&args, "a").unwrap().as_deref(), Some("x"));
        assert_eq!(opt_str(&args, "b").unwrap(), None);
        assert!(opt_str(&args, "n").is_err());
        assert!(req_str(&args, "b").is_err());
    }

    #[test]
    fn integer_and_selector_arguments() {
        let args = json!({"n": 3, "s": "x", "neg": -1, "id": "a::b", "file": "./src/a.rs"});
        assert_eq!(opt_usize(&args, "n").unwrap(), Some(3));
        assert_eq!(opt_usize(&args, "m").unwrap(), None);
        assert!(opt_usize(&args, "s").is_err());
        assert!(opt_usize(&args, "neg").is_err());
        let sel = selector(&args).unwrap();
        assert_eq!((sel.id.as_deref(), sel.name, sel.file.as_deref()), (Some("a::b"), None, Some("src/a.rs")));
        assert_eq!(selector_props().len(), 3);
    }
}
