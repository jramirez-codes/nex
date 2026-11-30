#!/usr/bin/env bash
# The nex-context token benchmark: on this repository, tokens (cl100k) for whole-file reads vs
# get_file_summary vs get_symbol_source over a sample of files and functions, and JSON vs the
# compact NCX1 format for each tool's output. Prints Markdown tables (those in
# nex-context/README.md). Usage: bench/context/run.sh
set -euo pipefail

repo=$(cd "$(dirname "$0")/../.." && pwd)
cargo test --manifest-path "$repo/Cargo.toml" --release -q -p nex-context --test bench -- --ignored --nocapture 2>&1 |
  sed -n '/^Indexed /,/^| all /p'
