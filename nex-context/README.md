# nex-context

A code-intelligence MCP server that saves agents tokens. It indexes a repository into symbols
and the references between them, and serves exactly the code an agent asks for (one symbol's
source, a file's signatures, an outline of the repository) instead of whole files.

```sh
nex-context index [ROOT]                 # index ROOT; later runs redo only changed files
nex-context serve [--root ROOT]          # serve MCP on stdin/stdout, indexing on the first call
nex-context outline [ROOT] [--prefix P]  # the files and their top-level symbols
nex-context symbol NAME [--root ROOT] [--file F]   # one symbol's source
nex-context savings [--verbose] [--json] [--model M] [--utc] [--reset]   # tokens saved
```

ROOT defaults to the git work tree you are in (else the current directory). The index lives in
`ROOT/.nex-context/index.db` (`--db PATH` to put it elsewhere); the directory ignores itself, so
it never shows in `git status`. Files `.gitignore` hides are not indexed. A file edited while
`serve` runs is indexed again the moment a tool reads it, so answers always match the file on
disk; an index of an older schema is rebuilt.

To use it from Claude Code, add it as an MCP server run in the repository:

```json
{ "mcpServers": { "nex-context": { "command": "nex-context", "args": ["serve"] } } }
```

## Tools

| Tool | Returns |
| --- | --- |
| `get_repo_outline` | the indexed files: language, lines, symbol count, top-level symbols |
| `get_file_summary` | one file's symbols: kind, qualified name, lines, signature, doc; no bodies |
| `get_symbol_source` | one symbol's source, by id or (qualified) name |

Every tool takes `limit`, `max_tokens` and `cursor` (pass a response's `next_cursor` back for the
next page) and `format`: responses are NCX1 by default (below), `"format": "json"` for JSON.
`search_symbols`, `find_usages`, `get_callers`, `get_call_chain` and
`get_editing_context` are registered but not listed until they are written.

## Saving tokens

**Wire format.** Responses are sent as NCX1: each table a header line
(`NCX1 tool=get_file_summary table=symbols rows=28 fields=id,kind,qual_name,file,lines,…`) followed by
tab-separated rows, each text block a header and its raw text. It is modeled on gortex's GCX1
and round-trips exactly; the spec is [`docs/wire-format.md`](docs/wire-format.md).

**Counting.** Tokens are counted with tiktoken's cl100k_base (a characters / 4 estimate if it
can't be loaded), on the bytes actually sent.

**The ledger** is honest about what was saved: a call is credited with the whole files it
stands in for (`get_symbol_source` for a function stands in for its file), each file at most
once per session and at most 8 files per call, and a call that credits no new file books
nothing. Each session appends one JSON line per credited call to its own file in
`$XDG_DATA_HOME/nex-context/ledger/` (`~/.local/share/…`; `~/Library/Application Support/…`
on macOS, `%APPDATA%\…` on Windows; `NEX_CONTEXT_LEDGER_DIR` to put it elsewhere), so
concurrent servers never step on each other; lines that can't be read are skipped.

**`nex-context savings`** adds it up for Today, Last 7 days and All time (local days, or
`--utc`): a bar, the percent saved, saved / whole-file tokens, and USD at a model's input price
(`--model`, default `claude-opus-5-5`; `NEX_CONTEXT_USD_PER_MTOK` overrides the price).
`--verbose` breaks each bucket down by tool, `--json` prints the same as JSON (a stable shape:
`nex-host savings` passes through to it), `--reset` clears the ledger.

## Benchmark

`bench/context/run.sh` indexes this repository and counts cl100k tokens for 20 files and 60 of
their functions. Results on the nex repository (363 files, 6,311 symbols, indexed in 0.4 s):

| Instead of reading whole files | Whole files | Tool output | Saved |
| --- | ---: | ---: | ---: |
| `get_file_summary`, per file | 80,129 | 31,493 | 60.7% |
| `get_symbol_source`, per function | 240,387 | 10,130 | 95.8% |

| Tool | Calls | JSON | Compact | Saved |
| --- | ---: | ---: | ---: | ---: |
| `get_repo_outline` | 1 | 2,107 | 1,552 | 26.3% |
| `get_file_summary` | 20 | 41,960 | 31,493 | 24.9% |
| `get_symbol_source` | 60 | 11,082 | 10,130 | 8.6% |
| all | 81 | 55,149 | 43,175 | 21.7% |

`get_symbol_source` gains least from the compact format because its output is mostly source
code, which both formats send nearly as is.

## Status

Rust is indexed fully. TypeScript/JavaScript, Python and Go are registered with their grammars
but have no tags queries yet, so their files are listed without symbols.

## Layout

See the module map at the top of [`src/lib.rs`](src/lib.rs). Languages are tree-sitter tags
queries (`src/lang/queries/*.scm`) plus a small `Language` implementation; tools, languages and
encoders each register from their own file.
