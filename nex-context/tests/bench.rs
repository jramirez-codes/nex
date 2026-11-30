//! The token benchmark (ignored; run it with `bench/context/run.sh`). It indexes the repository
//! it is built in and measures, with the cl100k tokenizer:
//!
//! - reading whole files vs `get_file_summary` vs `get_symbol_source`, for a sample of files and
//!   symbols, and
//! - JSON vs the compact NCX1 format, for each tool's output.
//!
//! It prints Markdown tables, the ones in `nex-context/README.md`.

use std::path::Path;

use serde_json::{Value, json};

use nex_context::Ctx;
use nex_context::index::index_repo;
use nex_context::lang::Languages;
use nex_context::model::NodeKind;
use nex_context::savings::Tokenizer;
use nex_context::savings::tokenizer::Cl100k;
use nex_context::store::SnapshotStore;
use nex_context::tools::registry::Registry;
use nex_context::wire::Encoder;
use nex_context::wire::compact::CompactEncoder;
use nex_context::wire::json::JsonEncoder;

/// Files sampled: every `STRIDE`-th indexed file that has at least `MIN_SYMBOLS` functions.
const SAMPLE_FILES: usize = 20;
const MIN_SYMBOLS: usize = 3;
/// Functions sampled per sampled file.
const SYMBOLS_PER_FILE: usize = 3;

/// The tokens of a tool's output, both ways.
#[derive(Default)]
struct Pair {
    calls: usize,
    json: usize,
    compact: usize,
}

impl Pair {
    fn add(&mut self, json: usize, compact: usize) {
        self.calls += 1;
        self.json += json;
        self.compact += compact;
    }
}

fn pct(part: usize, whole: usize) -> f64 {
    if whole == 0 { 0.0 } else { 100.0 * part as f64 / whole as f64 }
}

#[test]
#[ignore = "benchmark: run bench/context/run.sh"]
fn token_benchmark() {
    let root = std::fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap();
    let mut ctx = Ctx::new(Box::new(SnapshotStore::open_in_memory(&root).unwrap()));
    let started = std::time::Instant::now();
    let stats = index_repo(&root, ctx.store.as_mut(), &Languages::all()).unwrap();
    let tok = Cl100k;
    assert_eq!(tok.name(), "cl100k_base", "the benchmark needs the real tokenizer");
    let registry = Registry::all();

    // Sample files (sorted by path, spread evenly) with enough functions to sample.
    let files = ctx.store.files(None, 0, 1_000_000).unwrap();
    let candidates: Vec<_> = files
        .iter()
        .filter(|f| {
            let nodes = ctx.store.nodes_in_file(&f.path).unwrap();
            nodes.iter().filter(|n| matches!(n.kind, NodeKind::Function | NodeKind::Method)).count() >= MIN_SYMBOLS
        })
        .collect();
    let stride = (candidates.len() / SAMPLE_FILES).max(1);
    let sample: Vec<_> = candidates.iter().step_by(stride).take(SAMPLE_FILES).collect();

    let mut pairs: Vec<(&str, Pair)> = ["get_repo_outline", "get_file_summary", "get_symbol_source"].iter().map(|&t| (t, Pair::default())).collect();
    let mut call = |ctx: &Ctx, tool: &'static str, args: Value| -> usize {
        let result = registry.get(tool).unwrap().run(ctx, args).unwrap();
        let (json, compact) = (tok.count(&JsonEncoder.encode(tool, &result)), tok.count(&CompactEncoder.encode(tool, &result)));
        pairs.iter_mut().find(|(t, _)| *t == tool).unwrap().1.add(json, compact);
        compact
    };

    call(&ctx, "get_repo_outline", json!({}));
    let (mut whole, mut summaries, mut symbols, mut symbol_files, mut symbol_count) = (0, 0, 0, 0, 0);
    for file in &sample {
        let text = std::fs::read_to_string(root.join(&file.path)).unwrap();
        let file_tokens = tok.count(&text);
        whole += file_tokens;
        summaries += call(&ctx, "get_file_summary", json!({"file": file.path}));
        let nodes = ctx.store.nodes_in_file(&file.path).unwrap();
        for node in nodes.iter().filter(|n| matches!(n.kind, NodeKind::Function | NodeKind::Method)).take(SYMBOLS_PER_FILE) {
            symbols += call(&ctx, "get_symbol_source", json!({"id": node.id}));
            symbol_files += file_tokens;
            symbol_count += 1;
        }
    }

    println!("Indexed {} files ({} symbols) of {} in {} ms.\n", stats.scanned, stats.nodes, root.display(), started.elapsed().as_millis());
    println!("Reading code ({} files, {symbol_count} functions; cl100k tokens, compact output):\n", sample.len());
    println!("| Instead of reading whole files | Whole files | Tool output | Saved |");
    println!("| --- | ---: | ---: | ---: |");
    println!("| `get_file_summary`, per file | {whole} | {summaries} | {:.1}% |", 100.0 - pct(summaries, whole));
    println!("| `get_symbol_source`, per function | {symbol_files} | {symbols} | {:.1}% |", 100.0 - pct(symbols, symbol_files));
    println!("\nWire format (the same calls):\n");
    println!("| Tool | Calls | JSON | Compact | Saved |");
    println!("| --- | ---: | ---: | ---: | ---: |");
    let mut total = Pair::default();
    for (tool, p) in &pairs {
        println!("| `{tool}` | {} | {} | {} | {:.1}% |", p.calls, p.json, p.compact, 100.0 - pct(p.compact, p.json));
        total.calls += p.calls;
        total.json += p.json;
        total.compact += p.compact;
    }
    println!("| all | {} | {} | {} | {:.1}% |", total.calls, total.json, total.compact, 100.0 - pct(total.compact, total.json));
    assert!(total.compact < total.json, "compact must beat JSON");
}
