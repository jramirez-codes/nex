//! End to end, through the built binary: `nex-context index` twice over the Rust fixture repo
//! (the second run reindexes nothing), `outline` and `symbol`, and an MCP initialize /
//! tools/list / tools/call handshake with `nex-context serve` over stdio, calling every tool.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const BIN: &str = env!("CARGO_BIN_EXE_nex-context");

/// A copy of the Rust fixture repo in a temporary directory, so the index lands there.
fn fixture() -> tempfile::TempDir {
    fn copy(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let dest = to.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &dest);
            } else {
                std::fs::copy(entry.path(), dest).unwrap();
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    copy(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/rust")), dir.path());
    dir
}

/// The binary, keeping its savings ledger in `ledger` rather than the user's.
fn nex_context(ledger: &tempfile::TempDir) -> Command {
    let mut command = Command::new(BIN);
    command.env("NEX_CONTEXT_LEDGER_DIR", ledger.path());
    command
}

fn run(args: &[&str]) -> String {
    let ledger = tempfile::tempdir().unwrap();
    let out = nex_context(&ledger).args(args).output().unwrap();
    assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_second_index_run_reindexes_nothing() {
    let dir = fixture();
    let root = dir.path().to_str().unwrap();
    let first = run(&["index", root]);
    assert!(first.starts_with("indexed 3 files (3 changed, 0 removed)"), "{first}");
    let second = run(&["index", root]);
    assert!(second.starts_with("indexed 3 files (0 changed, 0 removed)"), "{second}");
    assert!(dir.path().join(".nex-context/index.snap").exists());
}

#[test]
fn outline_and_symbol_print_from_the_index() {
    let dir = fixture();
    let root = dir.path().to_str().unwrap();
    let outline: Value = serde_json::from_str(&run(&["outline", root, "--format", "json"])).unwrap();
    let rows = outline["blocks"][0]["rows"].as_array().unwrap();
    let paths: Vec<_> = rows.iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert_eq!(paths, ["src/lib.rs", "src/parser.rs", "src/util.rs"]);

    let symbol: Value = serde_json::from_str(&run(&["symbol", "Parser::new", "--root", root, "--format", "json"])).unwrap();
    let text = symbol["blocks"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("pub fn new(src: &str) -> Self"), "{text}");
}

#[test]
fn mcp_handshake_over_stdio() {
    let dir = fixture();
    let ledger = tempfile::tempdir().unwrap();
    let mut child = nex_context(&ledger)
        .args(["serve", "--root", dir.path().to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut call = |msg: Value| -> Option<Value> {
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
        msg.get("id")?;
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        Some(serde_json::from_str(&line).unwrap())
    };

    let init = call(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "test", "version": "0"}}}))
    .unwrap();
    assert_eq!(init["id"], 1);
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "nex-context");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    assert!(call(json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());

    let list = call(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"})).unwrap();
    let names: Vec<_> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    let all = [
        "get_repo_outline",
        "get_file_summary",
        "get_symbol_source",
        "search_symbols",
        "find_usages",
        "get_callers",
        "get_call_chain",
        "get_editing_context",
    ];
    for name in all {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }

    let summary = call(json!({"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {
        "name": "get_file_summary", "arguments": {"file": "src/parser.rs", "format": "json"}}}))
    .unwrap();
    assert_eq!(summary["result"]["isError"], false, "{summary}");
    let text = summary["result"]["content"][0]["text"].as_str().unwrap();
    let body: Value = serde_json::from_str(text).unwrap();
    let rows = body["blocks"][0]["rows"].as_array().unwrap();
    let new = rows.iter().find(|r| r["id"] == "src/parser.rs::Parser::new").unwrap();
    assert_eq!(new["signature"], "pub fn new(src: &str) -> Self");
    assert_eq!(new["doc"], "Make a parser over src.");

    // Without a format, the answer is NCX1.
    let compact = call(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {
        "name": "get_file_summary", "arguments": {"file": "src/parser.rs"}}}))
    .unwrap();
    assert_eq!(compact["result"]["isError"], false, "{compact}");
    let text = compact["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("NCX1 tool=get_file_summary table="), "{text}");

    let source = call(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {
        "name": "get_symbol_source", "arguments": {"name": "helper"}}}))
    .unwrap();
    assert_eq!(source["result"]["isError"], false, "{source}");
    let text = source["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("pub fn helper() -> usize"), "{text}");

    // Each retrieval tool answers over stdio, with the table it is documented to return.
    let retrieval = [
        ("search_symbols", json!({"pattern": "next_tok"}), "symbols", "Parser::next_token"),
        ("find_usages", json!({"name": "Token"}), "usages", "src/parser.rs::Parser::parse"),
        ("get_callers", json!({"name": "helper"}), "callers", "src/lib.rs::Config::new"),
        ("get_call_chain", json!({"name": "run", "depth": 2}), "call_chain", "src/util.rs::helper"),
        ("get_editing_context", json!({"id": "src/parser.rs::Parser::parse"}), "context", "src/lib.rs::run"),
    ];
    for (i, (name, mut arguments, table, needle)) in retrieval.into_iter().enumerate() {
        // JSON explicitly, so the test reads the same whatever the default format is.
        arguments["format"] = json!("json");
        let resp = call(json!({"jsonrpc": "2.0", "id": 100 + i, "method": "tools/call", "params": {
            "name": name, "arguments": arguments}}))
        .unwrap();
        assert_eq!(resp["result"]["isError"], false, "{name}: {resp}");
        let body: Value = serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        let block = body["blocks"].as_array().unwrap().iter().find(|b| b["name"] == table).unwrap_or_else(|| panic!("{name}: {body}"));
        assert!(block.to_string().contains(needle), "{name}: {block}");
    }
    let paged = call(json!({"jsonrpc": "2.0", "id": 120, "method": "tools/call", "params": {
        "name": "get_repo_outline", "arguments": {"limit": 1, "format": "json"}}}))
    .unwrap();
    let body: Value = serde_json::from_str(paged["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let cursor = body["next_cursor"].as_str().unwrap_or_else(|| panic!("{body}")).to_string();
    let next = call(json!({"jsonrpc": "2.0", "id": 121, "method": "tools/call", "params": {
        "name": "get_repo_outline", "arguments": {"limit": 1, "cursor": cursor, "format": "json"}}}))
    .unwrap();
    let body: Value = serde_json::from_str(next["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["blocks"][0]["rows"][0]["path"], "src/parser.rs", "{body}");

    let bad = call(json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {
        "name": "get_symbol_source", "arguments": {"name": "no_such_symbol"}}}))
    .unwrap();
    assert_eq!(bad["result"]["isError"], true);

    // An edit while serving: one line added above `helper`. The answer comes from the file as it
    // is now, not from the indexed offsets.
    let util = dir.path().join("src").join("util.rs");
    std::fs::write(&util, format!("// One more line on top.\n{}", std::fs::read_to_string(&util).unwrap())).unwrap();
    let edited = call(json!({"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {
        "name": "get_symbol_source", "arguments": {"name": "helper", "format": "json"}}}))
    .unwrap();
    assert_eq!(edited["result"]["isError"], false, "{edited}");
    let body: Value = serde_json::from_str(edited["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let text = body["blocks"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("pub fn helper() -> usize {"), "{text}");
    assert!(text.trim_end().ends_with('}'), "{text}");

    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn the_default_root_is_the_git_work_tree_and_the_index_stays_out_of_git() {
    let dir = fixture();
    let git = |args: &[&str]| {
        let out = Command::new("git").args(args).current_dir(dir.path()).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap()
    };
    git(&["init", "-q"]);
    let ledger = tempfile::tempdir().unwrap();
    let out = nex_context(&ledger).arg("index").current_dir(dir.path().join("src")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.starts_with("indexed 3 files"), "{stdout}");
    assert!(dir.path().join(".nex-context/index.snap").exists());
    let status = git(&["status", "--porcelain", "--untracked-files=all"]);
    assert!(!status.contains(".nex-context"), "{status}");
}

#[test]
fn serve_outside_any_repository_answers_but_refuses_tool_calls() {
    let dir = fixture();
    let db = dir.path().join("elsewhere.db");
    // With or without --db: only --root (or a git work tree) says what the repository is.
    for extra in [vec![], vec!["--db", db.to_str().unwrap()]] {
        let mut child = Command::new(BIN)
            .arg("serve")
            .args(&extra)
            .current_dir(dir.path())
            // Outside any work tree even if the temporary directory sits inside one.
            .env("GIT_CEILING_DIRECTORIES", dir.path().parent().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());
        let mut call = |msg: Value| -> Value {
            writeln!(stdin, "{msg}").unwrap();
            let mut line = String::new();
            stdout.read_line(&mut line).unwrap();
            serde_json::from_str(&line).unwrap()
        };
        let init = call(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}));
        assert_eq!(init["result"]["serverInfo"]["name"], "nex-context");
        let refused = call(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
            "name": "get_repo_outline", "arguments": {}}}));
        assert_eq!(refused["result"]["isError"], true, "{extra:?}: {refused}");
        assert!(refused["result"]["content"][0]["text"].as_str().unwrap().contains("not in a git work tree"), "{refused}");
        drop(stdin);
        assert!(child.wait().unwrap().success());
    }
    assert!(!dir.path().join(".nex-context").exists(), "nothing is written outside a repository");
    assert!(!db.exists(), "nor at --db");
}
