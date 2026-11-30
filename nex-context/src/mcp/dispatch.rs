//! One JSON-RPC request → its response.

use std::collections::HashSet;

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
whole files. Every tool takes limit, max_tokens and cursor; pass next_cursor back for more. Responses are NCX1 (tab-separated rows under a header line); pass format: \"json\" for JSON.";

/// Why a request gets an error response: a JSON-RPC code and message.
type Failure = (i64, String);

/// A successful tool call's savings, to book once its reply is on its way.
pub struct Booking {
    tool: String,
    files: Vec<String>,
    encoded: String,
}

/// The response to `req`, or None for a notification (a request without an id). A successful
/// tool call's savings are booked before it returns.
pub fn handle(ctx: &mut Ctx, registry: &Registry, req: Request) -> Option<Value> {
    let (reply, booking) = handle_deferred(ctx, registry, req);
    if let Some(booking) = booking {
        book(ctx, booking);
    }
    reply
}

/// [`handle`], leaving the savings of a successful tool call to [`book`].
pub fn handle_deferred(ctx: &mut Ctx, registry: &Registry, req: Request) -> (Option<Value>, Option<Booking>) {
    let Some(id) = req.id else {
        return (None, None);
    };
    let mut booking = None;
    let outcome = match req.method.as_str() {
        "initialize" => Ok(initialize(&req.params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(list_tools(registry)),
        "tools/call" => call_tool(ctx, registry, &req.params).map(|(result, savings)| {
            booking = savings;
            result
        }),
        method => Err((METHOD_NOT_FOUND, format!("unknown method {method}"))),
    };
    let reply = match outcome {
        Ok(result) => response(id, result),
        Err((code, message)) => error_response(id, code, &message),
    };
    (Some(reply), booking)
}

/// Book a call's savings. Bookkeeping never fails a call: errors are ignored.
pub fn book(ctx: &mut Ctx, booking: Booking) {
    let _ = hook::after_call(ctx, &booking.tool, &booking.files, &booking.encoded);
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
/// failures with `isError`. A successful result comes with its savings, to be booked.
fn call_tool(ctx: &mut Ctx, registry: &Registry, params: &Value) -> Result<(Value, Option<Booking>), Failure> {
    // A result that books no savings: the tool failed or never ran.
    let failed = |message: String| Ok((tool_result(message, true), None));
    let invalid = |message: String| (INVALID_PARAMS, message);
    let name = params.get("name").and_then(Value::as_str).ok_or_else(|| invalid("tools/call needs a name".to_string()))?;
    let tool = registry.get(name).ok_or_else(|| invalid(format!("unknown tool {name}")))?;
    let arguments = match params.get("arguments") {
        None => Value::Object(Map::new()),
        Some(v @ Value::Object(_)) => v.clone(),
        Some(_) => return Err(invalid("arguments must be an object".to_string())),
    };
    if !tool.available() {
        return failed(format!("not implemented yet: {name}"));
    }
    let encoder = match encoder_for(&arguments) {
        Ok(encoder) => encoder,
        Err(message) => return failed(message),
    };
    if let Some(why) = &ctx.call_error {
        return failed(why.clone());
    }
    // Once per call: pick up what other processes wrote to the index since the last one.
    if let Err(e) = ctx.store.sync() {
        return failed(format!("reading the index failed: {e}"));
    }
    if ctx.index_pending {
        let root = ctx.store.root().to_path_buf();
        match crate::index::index_repo(&root, ctx.store.as_mut(), &ctx.langs) {
            Ok(_) => ctx.index_pending = false,
            // Tried again on the next call; the server keeps running.
            Err(e) => return failed(format!("indexing {} failed: {e}", root.display())),
        }
    }
    match run_fresh(ctx, tool, arguments) {
        Ok(result) => {
            let encoded = encoder.encode(name, &result);
            let booking = Booking { tool: name.to_string(), files: result.files, encoded: encoded.clone() };
            Ok((tool_result(encoded, false), Some(booking)))
        }
        Err(e) => failed(e.to_string()),
    }
}

/// Run `tool`. While it finds files changed, created or deleted since they were indexed, bring
/// those files up to date and run it again, so answers always come from the files as they are
/// now. Every round must refresh a file not refreshed yet, so the loop ends (after big deletions
/// it takes as many rounds as the outline has pages of them). A file still stale after its
/// refresh (one the index leaves out, or one being rewritten as we go) ends it with an error.
pub(crate) fn run_fresh(ctx: &mut Ctx, tool: &dyn Tool, arguments: Value) -> crate::Result<ToolResult> {
    let mut refreshed: HashSet<String> = HashSet::new();
    loop {
        match tool.run(ctx, arguments.clone()) {
            Err(crate::Error::Stale { files }) => {
                let new: Vec<String> = files.iter().filter(|f| !refreshed.contains(*f)).cloned().collect();
                if new.is_empty() {
                    return Err(crate::Error::NotFound(format!(
                        "{} is not indexed: it is ignored, hidden, too large, unreadable or not a language nex-context reads",
                        files.join(", ")
                    )));
                }
                let root = ctx.store.root().to_path_buf();
                crate::index::update_files(&root, ctx.store.as_mut(), &ctx.langs, &new)?;
                refreshed.extend(new);
            }
            other => return other,
        }
    }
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
    use crate::savings::{CallRecord, Credit, FileTokens, Ledger};
    use crate::store::{SnapshotStore, Store, default_index_path};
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
        Ctx::new(Box::new(SnapshotStore::open_in_memory(Path::new(".")).unwrap()))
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
        for name in [
            "get_repo_outline",
            "get_file_summary",
            "get_symbol_source",
            "search_symbols",
            "find_usages",
            "get_callers",
            "get_call_chain",
            "get_editing_context",
        ] {
            assert!(names.contains(&name), "{name}");
        }
    }

    #[test]
    fn calls_a_tool() {
        let (default, is_error) = call(json!({"name": "echo"}));
        assert!(!is_error, "{default}");
        assert_eq!(call(json!({"name": "echo", "arguments": {"format": "compact"}})), (default.clone(), false));
        let (tool, result) = crate::wire::compact::decode(&default).unwrap();
        let mut echoes = Table::new("echoes", &[("a", ColType::Str), ("n", ColType::Int)]);
        echoes.push(vec!["x".into(), 1i64.into()]);
        assert_eq!(tool, "echo");
        assert_eq!(result.blocks, [wire::Block::Table(echoes)]);

        let (text, is_error) = call(json!({"name": "echo", "arguments": {"format": "json"}}));
        assert!(!is_error, "{text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v, json!({"blocks": [{"type": "table", "name": "echoes", "rows": [{"a": "x", "n": 1}]}]}));
    }

    /// What a [`Spy`] saw: the tool, the tokens returned and the files.
    type Calls = Arc<Mutex<Vec<(String, usize, Vec<String>)>>>;

    /// Records each call, then fails or not.
    struct Spy {
        calls: Calls,
        fail: bool,
    }

    impl Ledger for Spy {
        fn record(&mut self, _session: &Session, call: &CallRecord<'_>, _file_tokens: &FileTokens<'_>) -> crate::Result<Credit> {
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
    fn a_deferred_call_is_booked_only_when_asked() {
        let calls = Calls::default();
        let mut ctx = ctx();
        ctx.ledger = Box::new(Spy { calls: calls.clone(), fail: false });
        let registry = registry();
        let mut defer = |method: &str, params: Value| {
            let req = Request { id: Some(json!(1)), method: method.into(), params };
            handle_deferred(&mut ctx, &registry, req)
        };
        for (method, params) in [
            ("tools/call", json!({"name": "failing"})),
            ("tools/call", json!({"name": "unavailable"})),
            ("tools/call", json!({"name": "nope"})),
            ("initialize", json!({})),
            ("ping", Value::Null),
            ("tools/list", Value::Null),
            ("resources/list", Value::Null),
        ] {
            let (reply, booking) = defer(method, params.clone());
            assert!(reply.is_some(), "{method} {params}");
            assert!(booking.is_none(), "{method} {params}");
        }
        let (reply, booking) = defer("tools/call", json!({"name": "echo"}));
        let reply = reply.unwrap();
        let sent = reply["result"]["content"][0]["text"].as_str().unwrap();
        let booking = booking.unwrap();
        assert_eq!((booking.tool.as_str(), booking.encoded.as_str()), ("echo", sent));
        assert_eq!(booking.files, ["src/a.rs"]);
        assert!(calls.lock().unwrap().is_empty(), "nothing is booked before `book`");
        book(&mut ctx, booking);
        assert_eq!(*calls.lock().unwrap(), [("echo".to_string(), ctx.tokenizer.count(sent), vec!["src/a.rs".to_string()])]);
    }

    #[test]
    fn a_call_sees_what_another_process_indexed() {
        let dir = tempfile::tempdir().unwrap();
        let db = default_index_path(dir.path());
        let mut ctx = Ctx::new(Box::new(SnapshotStore::open(dir.path(), &db).unwrap()));
        let mut other = SnapshotStore::open(dir.path(), &db).unwrap();
        let src = "pub fn fresh() {}\n";
        std::fs::write(dir.path().join("a.rs"), src).unwrap();
        let lang = Languages::all();
        let index = crate::index::extract::extract("a.rs", src.as_bytes(), lang.get("rust").unwrap()).unwrap();
        other.apply(&[index], &[]).unwrap();
        let found = call_on(&mut ctx, &Registry::all(), "search_symbols", json!({"pattern": "fresh"}));
        assert_eq!(found["isError"], false, "{found}");
        assert!(text(&found).contains("fresh") && text(&found).contains("a.rs"), "{found}");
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

    /// Call tool `name`, in JSON (which these tests parse) unless `arguments` says otherwise.
    fn call_on(ctx: &mut Ctx, registry: &Registry, name: &str, mut arguments: Value) -> Value {
        if let Some(args) = arguments.as_object_mut() {
            args.entry("format").or_insert_with(|| json!("json"));
        }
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
        let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(dir.path()).unwrap()));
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
        let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(dir.path()).unwrap()));
        crate::index::index_repo(dir.path(), ctx.store.as_mut(), &Languages::all()).unwrap();
        let registry = Registry::all();
        // One line added above: the indexed offsets now point into the wrong text.
        std::fs::write(&a, "// A new first line.\n/// Slows everything down.\npub fn alpha() -> u32 {\n    2\n}\n").unwrap();
        let found = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "alpha", "format": "json"}));
        assert_eq!(found["isError"], false, "{found}");
        let body: Value = serde_json::from_str(&text(&found)).unwrap();
        assert_eq!(body["blocks"][0]["text"], "pub fn alpha() -> u32 {\n    2\n}");
        assert_eq!(body["blocks"][0]["label"], "a.rs:3-5 alpha");

        let summary = call_on(&mut ctx, &registry, "get_file_summary", json!({"file": "a.rs", "format": "json"}));
        let body: Value = serde_json::from_str(&text(&summary)).unwrap();
        assert_eq!(body["blocks"][0]["rows"][0]["lines"], "3-5");

        // Gone from disk: the index drops it and the call says so.
        std::fs::remove_file(&a).unwrap();
        let gone = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "alpha", "format": "json"}));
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
        let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(dir.path()).unwrap()));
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
        assert!(text(&summary).contains("README.md is not indexed"), "{summary}");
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

    #[test]
    fn nothing_outside_the_repository_is_read_or_indexed() {
        let outer = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(outer.path().join("secret")).unwrap();
        std::fs::write(outer.path().join("secret/keys.rs"), "pub fn key() -> u64 { 42 }\n").unwrap();
        let root = outer.path().join("repo");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.rs"), "pub fn a() {}\n").unwrap();
        let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(&root).unwrap()));
        crate::index::index_repo(&root, ctx.store.as_mut(), &Languages::all()).unwrap();
        let registry = Registry::all();
        for (tool, args) in [
            ("get_symbol_source", json!({"name": "key", "file": "../secret/keys.rs"})),
            ("get_file_summary", json!({"file": "../secret/keys.rs"})),
            ("get_file_summary", json!({"file": outer.path().join("secret/keys.rs").to_str().unwrap()})),
        ] {
            let result = call_on(&mut ctx, &registry, tool, args);
            assert_eq!(result["isError"], true, "{tool}: {result}");
            assert!(text(&result).contains("outside the repository"), "{result}");
        }
        assert_eq!(ctx.store.counts().unwrap().files, 1);
        assert!(!text(&call_on(&mut ctx, &registry, "get_repo_outline", json!({}))).contains("keys"));
    }

    #[test]
    fn ignored_and_hidden_files_are_not_indexed_on_demand() {
        let (dir, mut ctx) = indexed(&[(".gitignore", "ignored/\n"), ("a.rs", "pub fn a() {}\n")]);
        for path in ["ignored/gen.rs", ".hidden/h.rs"] {
            let full = dir.path().join(path);
            std::fs::create_dir_all(full.parent().unwrap()).unwrap();
            std::fs::write(full, "pub fn generated() {}\n").unwrap();
        }
        let registry = Registry::all();
        for path in ["ignored/gen.rs", ".hidden/h.rs"] {
            let result = call_on(&mut ctx, &registry, "get_file_summary", json!({"file": path}));
            assert_eq!(result["isError"], true, "{result}");
            assert!(text(&result).contains("is not indexed: it is ignored"), "{result}");
            let source = call_on(&mut ctx, &registry, "get_symbol_source", json!({"name": "generated", "file": path}));
            assert_eq!(source["isError"], true, "{source}");
            assert!(ctx.store.file(path).unwrap().is_none(), "{path}");
        }
    }

    #[test]
    fn the_outline_survives_deleting_most_of_the_repository() {
        let files: Vec<(String, String)> = (0..30).map(|i| (format!("f{i:02}.rs"), format!("pub fn f{i}() {{}}\n"))).collect();
        let refs: Vec<(&str, &str)> = files.iter().map(|(p, s)| (p.as_str(), s.as_str())).collect();
        let (dir, mut ctx) = indexed(&refs);
        // The first 25 go, so the first page needs a dozen refreshes (limit 2) to reach a file.
        for (path, _) in files.iter().take(25) {
            std::fs::remove_file(dir.path().join(path)).unwrap();
        }
        let outline = call_on(&mut ctx, &Registry::all(), "get_repo_outline", json!({"limit": 2}));
        assert_eq!(outline["isError"], false, "{outline}");
        let body: Value = serde_json::from_str(&text(&outline)).unwrap();
        let paths: Vec<_> = body["blocks"][0]["rows"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap().to_string()).collect();
        assert_eq!(paths, ["f25.rs", "f26.rs"]);
        assert_eq!(ctx.store.counts().unwrap().files, 5);
    }

    #[cfg(unix)]
    #[test]
    fn an_unreadable_file_is_dropped_not_fatal() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, mut ctx) = indexed(&[("a.rs", "pub fn a() {}\n"), ("b.rs", "pub fn b() {}\n")]);
        let b = dir.path().join("b.rs");
        std::fs::set_permissions(&b, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::read(&b).is_ok() {
            return; // Running as root: nothing is unreadable.
        }
        let outline = call_on(&mut ctx, &Registry::all(), "get_repo_outline", json!({}));
        std::fs::set_permissions(&b, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(outline["isError"], false, "{outline}");
        let body: Value = serde_json::from_str(&text(&outline)).unwrap();
        assert_eq!(body["blocks"][0]["rows"].as_array().unwrap().len(), 1, "{outline}");
    }
}
