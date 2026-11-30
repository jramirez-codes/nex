//! One JSON-RPC request → its response.

use serde_json::{Map, Value, json};

use crate::ctx::Ctx;
use crate::mcp::PROTOCOL_VERSION;
use crate::mcp::protocol::{INVALID_PARAMS, METHOD_NOT_FOUND, Request, SUPPORTED_VERSIONS, error_response, response};
use crate::savings::hook;
use crate::tools::Tool;
use crate::tools::registry::Registry;
use crate::wire::{self, DEFAULT_FORMAT, Encoder, ToolResult};

/// What `initialize` tells the agent about using this server.
const INSTRUCTIONS: &str = "nex-context serves this repository's code by symbol. Start with get_repo_outline to find files, \
read a file's signatures with get_file_summary, and fetch just the code you need with get_symbol_source instead of reading \
whole files. Every tool takes limit, max_tokens and cursor; pass next_cursor back for more.";

/// Why a request gets an error response: a JSON-RPC code and message.
type Failure = (i64, String);

/// The response to `req`, or None for a notification (a request without an id).
pub fn handle(ctx: &mut Ctx, registry: &Registry, req: Request) -> Option<Value> {
    let id = req.id?;
    let outcome = match req.method.as_str() {
        "initialize" => Ok(initialize(&req.params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(list_tools(registry)),
        "tools/call" => call_tool(ctx, registry, &req.params),
        method => Err((METHOD_NOT_FOUND, format!("unknown method {method}"))),
    };
    Some(match outcome {
        Ok(result) => response(id, result),
        Err((code, message)) => error_response(id, code, &message),
    })
}

fn initialize(params: &Value) -> Value {
    let version = params.get("protocolVersion").and_then(Value::as_str).filter(|v| SUPPORTED_VERSIONS.contains(v)).unwrap_or(PROTOCOL_VERSION);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "nex-context", "version": env!("CARGO_PKG_VERSION")},
        "instructions": INSTRUCTIONS,
    })
}

fn list_tools(registry: &Registry) -> Value {
    let tools: Vec<Value> = registry.listed().map(|t| json!({"name": t.name(), "description": t.description(), "inputSchema": t.schema()})).collect();
    json!({"tools": tools})
}

/// A protocol error for a malformed call; otherwise a tool result, which reports the tool's own
/// failures with `isError`.
fn call_tool(ctx: &mut Ctx, registry: &Registry, params: &Value) -> Result<Value, Failure> {
    let invalid = |message: String| (INVALID_PARAMS, message);
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| invalid("tools/call needs a name".to_string()))?;
    let tool = registry.get(name).ok_or_else(|| invalid(format!("unknown tool {name}")))?;
    let arguments = match params.get("arguments") {
        None => Value::Object(Map::new()),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => return Err(invalid("arguments must be an object".to_string())),
    };
    if !tool.available() {
        return Ok(tool_result(format!("not implemented yet: {name}"), true));
    }
    let encoder = match encoder_for(&arguments) {
        Ok(encoder) => encoder,
        Err(message) => return Ok(tool_result(message, true)),
    };
    if let Some(why) = &ctx.call_error {
        return Ok(tool_result(why.clone(), true));
    }
    if ctx.index_pending {
        let root = ctx.store.root().to_path_buf();
        match crate::index::index_repo(&root, ctx.store.as_mut(), &ctx.langs) {
            Ok(_) => ctx.index_pending = false,
            // Tried again on the next call; the server keeps running.
            Err(e) => return Ok(tool_result(format!("indexing {} failed: {e}", root.display()), true)),
        }
    }
    Ok(match run_fresh(ctx, tool, arguments) {
        Ok(result) => {
            let encoded = encoder.encode(&result);
            // Savings are bookkeeping: they must never fail a call.
            let _ = hook::after_call(ctx, name, &result, &encoded);
            tool_result(encoded, false)
        }
        Err(e) => tool_result(e.to_string(), true),
    })
}

/// At most this many refreshes for one call (each one brings every file it reported up to date).
const MAX_REFRESHES: usize = 8;

/// Run `tool`. While it finds files changed, created or deleted since they were indexed, bring
/// those files up to date and run it again, so answers always come from the files as they are
/// now. A file still stale after it was refreshed (one no language indexes, or one being
/// rewritten as we go) ends the loop with an error naming it.
fn run_fresh(ctx: &mut Ctx, tool: &dyn Tool, arguments: Value) -> crate::Result<ToolResult> {
    let mut refreshed: Vec<String> = Vec::new();
    for _ in 0..MAX_REFRESHES {
        match tool.run(ctx, arguments.clone()) {
            Err(crate::Error::Stale { files }) => {
                let new: Vec<String> = files.iter().filter(|f| !refreshed.contains(f)).cloned().collect();
                if new.is_empty() {
                    return Err(crate::Error::NotFound(format!("{} could not be indexed (not a supported source file?)", files.join(", "))));
                }
                let root = ctx.store.root().to_path_buf();
                crate::index::update_files(&root, ctx.store.as_mut(), &ctx.langs, &new)?;
                refreshed.extend(new);
            }
            other => return other,
        }
    }
    Err(crate::Error::NotFound(format!("files kept changing while being indexed: {}", refreshed.join(", "))))
}

/// The encoder the `format` argument names.
fn encoder_for(arguments: &Value) -> Result<Box<dyn Encoder>, String> {
    let format = match arguments.get("format") {
        None => DEFAULT_FORMAT,
        Some(v) => v.as_str().ok_or_else(|| "format must be a string".to_string())?,
    };
    wire::encoder(format).ok_or_else(|| format!("unknown format {format}"))
}

fn tool_result(text: String, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::lang::Languages;
    use crate::savings::{CallRecord, Credit, Ledger};
    use crate::store::SqliteStore;
    use crate::tools::{Args, Tool, schema};
    use crate::wire::{ColType, Table, ToolResult};
    use crate::{Error, Session};
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    pub(crate) struct Echo;

    impl Tool for Echo {
        fn name(&self) -> &'static str {
            "echo"
        }

        fn description(&self) -> &'static str {
            "One fixed row."
        }

        fn schema(&self) -> Value {
            schema(json!({}), &[])
        }

        fn run(&self, _ctx: &Ctx, _args: Args) -> crate::Result<ToolResult> {
            let mut table = Table::new("echoes", &[("a", ColType::Str), ("n", ColType::Int)]);
            table.push(vec!["x".into(), 1i64.into()]);
            Ok(ToolResult { blocks: vec![wire::Block::Table(table)], files: vec!["src/a.rs".into()], ..ToolResult::default() })
        }
    }

    struct Failing;

    impl Tool for Failing {
        fn name(&self) -> &'static str {
            "failing"
        }

        fn description(&self) -> &'static str {
            "Always fails."
        }

        fn schema(&self) -> Value {
            schema(json!({}), &[])
        }

        fn run(&self, _ctx: &Ctx, _args: Args) -> crate::Result<ToolResult> {
            Err(Error::InvalidArgs("bad".into()))
        }
    }

    struct Unavailable;

    impl Tool for Unavailable {
        fn name(&self) -> &'static str {
            "unavailable"
        }

        fn description(&self) -> &'static str {
            "Not there yet."
        }

        fn schema(&self) -> Value {
            schema(json!({}), &[])
        }

        fn run(&self, _ctx: &Ctx, _args: Args) -> crate::Result<ToolResult> {
            Ok(ToolResult::default())
        }

        fn available(&self) -> bool {
            false
        }
    }

    pub(crate) fn ctx() -> Ctx {
        Ctx::new(Box::new(SqliteStore::open_in_memory(Path::new(".")).unwrap()))
    }

    fn registry() -> Registry {
        Registry::from_vec(vec![Box::new(Echo), Box::new(Failing), Box::new(Unavailable)])
    }

    fn send_to(ctx: &mut Ctx, registry: &Registry, method: &str, params: Value) -> Value {
        let req = Request { id: Some(json!(1)), method: method.into(), params };
        let resp = handle(ctx, registry, req).unwrap();
        assert_eq!((&resp["jsonrpc"], &resp["id"]), (&json!("2.0"), &json!(1)));
        resp
    }

    fn send(method: &str, params: Value) -> Value {
        send_to(&mut ctx(), &registry(), method, params)
    }

    /// A tool call's text and `isError`.
    fn call(params: Value) -> (String, bool) {
        let resp = send("tools/call", params);
        let result = &resp["result"];
        assert_eq!(result["content"][0]["type"], "text", "{resp}");
        (result["content"][0]["text"].as_str().unwrap().to_string(), result["isError"].as_bool().unwrap())
    }

    #[test]
    fn initialize_negotiates_the_version() {
        for version in SUPPORTED_VERSIONS {
            assert_eq!(send("initialize", json!({"protocolVersion": version}))["result"]["protocolVersion"], *version);
        }
        for params in [json!({"protocolVersion": "1999-01-01"}), json!({}), Value::Null] {
            assert_eq!(send("initialize", params)["result"]["protocolVersion"], PROTOCOL_VERSION);
        }
        let result = &send("initialize", Value::Null)["result"];
        assert_eq!(result["serverInfo"], json!({"name": "nex-context", "version": env!("CARGO_PKG_VERSION")}));
        assert_eq!(result["capabilities"], json!({"tools": {"listChanged": false}}));
        assert_eq!(result["instructions"], INSTRUCTIONS);
    }

    #[test]
    fn notifications_get_no_response() {
        for method in ["notifications/initialized", "notifications/cancelled", "tools/call", "nope"] {
            let req = Request { id: None, method: method.into(), params: Value::Null };
            assert_eq!(handle(&mut ctx(), &registry(), req), None, "{method}");
        }
    }

    #[test]
    fn ping() {
        assert_eq!(send("ping", Value::Null)["result"], json!({}));
    }

    fn listed_names(resp: &Value) -> Vec<&str> {
        resp["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect()
    }

    #[test]
    fn lists_the_available_tools() {
        let resp = send("tools/list", Value::Null);
        assert_eq!(listed_names(&resp), ["echo", "failing"]);
        for tool in resp["result"]["tools"].as_array().unwrap() {
            assert!(tool["inputSchema"].is_object());
            assert!(tool["description"].is_string());
        }
    }

    #[test]
    fn lists_the_real_tools() {
        let resp = send_to(&mut ctx(), &Registry::all(), "tools/list", Value::Null);
        let names = listed_names(&resp);
        for name in ["get_repo_outline", "get_file_summary", "get_symbol_source"] {
            assert!(names.contains(&name), "{name}");
        }
        assert!(!names.contains(&"get_callers"));
    }

    #[test]
    fn calls_a_tool() {
        for params in [json!({"name": "echo"}), json!({"name": "echo", "arguments": {"format": "json"}})] {
            let (text, is_error) = call(params);
            assert!(!is_error, "{text}");
            let v: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v, json!({"blocks": [{"type": "table", "name": "echoes", "rows": [{"a": "x", "n": 1}]}]}));
        }
        let (text, is_error) = call(json!({"name": "echo", "arguments": {"format": "compact"}}));
        assert!(!is_error && !text.is_empty(), "{text}");
    }

    /// What a [`Spy`] saw: the tool, the tokens returned and the files.
    type Calls = Arc<Mutex<Vec<(String, usize, Vec<String>)>>>;

    /// Records each call, then fails or not.
    struct Spy {
        calls: Calls,
        fail: bool,
    }

    impl Ledger for Spy {
        fn record(&mut self, _session: &Session, call: &CallRecord<'_>) -> crate::Result<Credit> {
            self.calls.lock().unwrap().push((call.tool.to_string(), call.returned_tokens, call.files.to_vec()));
            if self.fail { Err(Error::NotFound("ledger".into())) } else { Ok(Credit::default()) }
        }
    }

    #[test]
    fn successful_calls_reach_the_ledger_and_its_errors_are_ignored() {
        for fail in [false, true] {
            let calls = Calls::default();
            let mut ctx = ctx();
            ctx.ledger = Box::new(Spy { calls: calls.clone(), fail });
            let resp = send_to(&mut ctx, &registry(), "tools/call", json!({"name": "echo"}));
            assert_eq!(resp["result"]["isError"], false);
            let tokens = ctx.tokenizer.count(resp["result"]["content"][0]["text"].as_str().unwrap());
            send_to(&mut ctx, &registry(), "tools/call", json!({"name": "failing"}));
            assert_eq!(*calls.lock().unwrap(), [("echo".to_string(), tokens, vec!["src/a.rs".to_string()])]);
        }
    }

    #[test]
    fn tool_failures_are_tool_results() {
        assert_eq!(call(json!({"name": "failing"})), ("invalid arguments: bad".to_string(), true));
        assert_eq!(call(json!({"name": "unavailable"})), ("not implemented yet: unavailable".to_string(), true));
        assert_eq!(call(json!({"name": "echo", "arguments": {"format": "nope"}})), ("unknown format nope".to_string(), true));
        assert_eq!(call(json!({"name": "echo", "arguments": {"format": 1}})), ("format must be a string".to_string(), true));
    }

    #[test]
    fn malformed_calls_are_protocol_errors() {
        for (params, message) in [
            (json!({"name": "nope"}), "unknown tool nope"),
            (json!({}), "tools/call needs a name"),
            (json!({"name": 3}), "tools/call needs a name"),
            (Value::Null, "tools/call needs a name"),
            (json!(["echo"]), "tools/call needs a name"),
            (json!({"name": "echo", "arguments": []}), "arguments must be an object"),
            (json!({"name": "echo", "arguments": null}), "arguments must be an object"),
        ] {
            let resp = send("tools/call", params);
            assert_eq!(resp["error"], json!({"code": INVALID_PARAMS, "message": message}));
        }
    }

    #[test]
    fn unknown_methods() {
        let resp = send("resources/list", Value::Null);
        assert_eq!(resp["error"], json!({"code": METHOD_NOT_FOUND, "message": "unknown method resources/list"}));
    }

    fn call_on(ctx: &mut Ctx, registry: &Registry, name: &str, arguments: Value) -> Value {
        let req = Request { id: Some(json!(1)), method: "tools/call".into(), params: json!({"name": name, "arguments": arguments}) };
        handle(ctx, registry, req).unwrap()["result"].clone()
    }

    fn text(result: &Value) -> String {
        result["content"][0]["text"].as_str().unwrap().to_string()
    }

    #[test]
    fn a_pending_index_runs_before_the_first_tool_call_only() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rs"), "pub fn alpha() {}\n").unwrap();
        let mut ctx = Ctx::new(Box::new(SqliteStore::open_in_memory(dir.path()).unwrap()));
        ctx.index_pending = true;
        let registry = Registry::all();
        let init = handle(&mut ctx, &registry, Request { id: Some(json!(0)), method: "initialize".into(), params: json!({}) });
        assert!(init.is_some());
        assert!(ctx.index_pending, "initialize doesn't wait for the index");
        let found = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "alpha"}));
        assert_eq!(found["isError"], false, "{found}");
        assert!(!ctx.index_pending);
        assert!(text(&found).contains("pub fn alpha() {}"));
    }

    #[test]
    fn a_file_edited_since_indexing_is_reindexed_and_the_call_answered_from_it() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.rs");
        std::fs::write(&a, "/// Slows everything down.\npub fn alpha() -> u32 {\n    1\n}\n").unwrap();
        let mut ctx = Ctx::new(Box::new(SqliteStore::open_in_memory(dir.path()).unwrap()));
        crate::index::index_repo(dir.path(), ctx.store.as_mut(), &Languages::all()).unwrap();
        let registry = Registry::all();
        // One line added above: the indexed offsets now point into the wrong text.
        std::fs::write(&a, "// A new first line.\n/// Slows everything down.\npub fn alpha() -> u32 {\n    2\n}\n").unwrap();
        let found = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "alpha"}));
        assert_eq!(found["isError"], false, "{found}");
        let body: Value = serde_json::from_str(&text(&found)).unwrap();
        assert_eq!(body["blocks"][0]["text"], "pub fn alpha() -> u32 {\n    2\n}");
        assert_eq!(body["blocks"][0]["label"], "a.rs:3-5 alpha");

        let summary = call_on(&mut ctx, &registry, "get_file_summary", json!({"file": "a.rs"}));
        let body: Value = serde_json::from_str(&text(&summary)).unwrap();
        assert_eq!(body["blocks"][0]["rows"][0]["lines"], "3-5");

        // Gone from disk: the index drops it and the call says so.
        std::fs::remove_file(&a).unwrap();
        let gone = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "alpha"}));
        assert_eq!(gone["isError"], true);
        assert!(text(&gone).contains("no symbol named alpha"), "{gone}");
    }

    fn indexed(files: &[(&str, &str)]) -> (tempfile::TempDir, Ctx) {
        let dir = tempfile::tempdir().unwrap();
        for (path, src) in files {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, src).unwrap();
        }
        let mut ctx = Ctx::new(Box::new(SqliteStore::open_in_memory(dir.path()).unwrap()));
        crate::index::index_repo(dir.path(), ctx.store.as_mut(), &Languages::all()).unwrap();
        (dir, ctx)
    }

    #[test]
    fn matches_in_several_edited_files_are_all_refreshed() {
        let (dir, mut ctx) = indexed(&[("a.rs", "pub fn go() -> u8 {\n    1\n}\n"), ("b.rs", "pub fn go() -> u8 {\n    2\n}\n")]);
        for (path, n) in [("a.rs", 10), ("b.rs", 20)] {
            std::fs::write(dir.path().join(path), format!("// moved\npub fn go() -> u8 {{\n    {n}\n}}\n")).unwrap();
        }
        let found = call_on(&mut ctx, &Registry::all(), "get_symbol_source", json!({"name": "go"}));
        assert_eq!(found["isError"], false, "{found}");
        let body: Value = serde_json::from_str(&text(&found)).unwrap();
        let texts: Vec<_> = body["blocks"].as_array().unwrap().iter().map(|b| b["text"].as_str().unwrap().to_string()).collect();
        assert_eq!(texts, ["pub fn go() -> u8 {\n    10\n}", "pub fn go() -> u8 {\n    20\n}"]);
    }

    #[test]
    fn files_created_or_deleted_mid_session_are_picked_up() {
        let (dir, mut ctx) = indexed(&[("a.rs", "pub fn a() {}\n"), ("b.rs", "pub fn b() {}\n")]);
        let registry = Registry::all();
        std::fs::write(dir.path().join("new.rs"), "pub fn fresh() {}\n").unwrap();
        let summary = call_on(&mut ctx, &registry, "get_file_summary", json!({"file": "new.rs"}));
        assert_eq!(summary["isError"], false, "{summary}");
        assert!(text(&summary).contains("pub fn fresh()"), "{summary}");
        let source = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "fresh", "file": "new.rs"}));
        assert_eq!(source["isError"], false, "{source}");

        std::fs::remove_file(dir.path().join("b.rs")).unwrap();
        let outline = call_on(&mut ctx, &registry, "get_repo_outline", json!({}));
        assert_eq!(outline["isError"], false, "{outline}");
        let body: Value = serde_json::from_str(&text(&outline)).unwrap();
        let paths: Vec<_> = body["blocks"][0]["rows"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap().to_string()).collect();
        assert_eq!(paths, ["a.rs", "new.rs"]);
    }

    #[test]
    fn a_file_on_disk_no_language_indexes_ends_with_an_error_not_a_loop() {
        let (dir, mut ctx) = indexed(&[("a.rs", "pub fn a() {}\n")]);
        std::fs::write(dir.path().join("README.md"), "# hi\n").unwrap();
        let summary = call_on(&mut ctx, &Registry::all(), "get_file_summary", json!({"file": "README.md"}));
        assert_eq!(summary["isError"], true);
        assert!(text(&summary).contains("README.md could not be indexed"), "{summary}");
    }

    #[test]
    fn absolute_paths_inside_the_repository_are_found() {
        let (dir, mut ctx) = indexed(&[("src/a.rs", "pub fn a() {}\n"), ("src/b.rs", "pub fn a() {}\n")]);
        let registry = Registry::all();
        let abs = dir.path().join("src").join("a.rs").to_str().unwrap().to_string();
        let summary = call_on(&mut ctx, &registry, "get_file_summary", json!({"file": abs}));
        assert_eq!(summary["isError"], false, "{summary}");
        let source = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "a", "file": abs}));
        let body: Value = serde_json::from_str(&text(&source)).unwrap();
        assert_eq!(body["blocks"].as_array().unwrap().len(), 1, "{source}");
    }

    #[test]
    fn a_call_error_refuses_every_tool_call() {
        let mut ctx = ctx();
        ctx.call_error = Some("not serving any repository".into());
        let result = call_on(&mut ctx, &Registry::all(), "get_repo_outline", json!({}));
        assert_eq!(result["isError"], true);
        assert_eq!(text(&result), "not serving any repository");
    }
}
