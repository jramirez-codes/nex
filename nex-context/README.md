# nex-context

A code-intelligence MCP server that saves agents tokens. It indexes a repository into symbols
and the references between them, and serves exactly the code an agent asks for (one symbol's
source, a file's signatures, an outline of the repository) instead of whole files.

```sh
nex-context index [ROOT]                 # index ROOT; later runs redo only changed files
nex-context serve [--root ROOT]          # serve MCP on stdin/stdout, indexing on the first call
nex-context outline [ROOT] [--prefix P]  # the files and their top-level symbols
nex-context symbol NAME [--root ROOT] [--file F]   # one symbol's source
```

ROOT defaults to the git work tree you are in (else the current directory). The index lives in
`ROOT/.nex-context/index.snap` (`--db PATH` to put it elsewhere); the directory ignores itself, so
it never shows in `git status`. Files `.gitignore` hides are not indexed. A file edited while
`serve` runs is indexed again the moment a tool reads it, so answers always match the file on
disk; a corrupt index, or one of an older format, is rebuilt.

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
next page) and `format`. `search_symbols`, `find_usages`, `get_callers`, `get_call_chain` and
`get_editing_context` are registered but not listed until they are written.

## Status

Rust is indexed fully. TypeScript/JavaScript, Python and Go are registered with their grammars
but have no tags queries yet, so their files are listed without symbols. The compact wire
format, tiktoken counting and the savings ledger (`nex-context savings`) are still to come.

## The index

The index is one snapshot file: a header (magic, format version, payload length, blake3 of the
payload) and the whole index, postcard-encoded: every file's record with its content hash, the
symbols, the raw references and the resolved edges. A reader loads it and builds hash maps
(by id, name, qualified name, file) and edge lists both ways; lookups don't touch the disk.

- **Atomic writes.** A write goes to a temporary file in the same directory, is fsynced, then
  renamed over the snapshot, so a reader sees the old index or the new one, never part of one.
  A run killed between storing files and resolving edges leaves the edges marked stale, and the
  next run resolves them.
- **Many processes.** Writers (`nex-context index`, or a `serve` updating a file) take a lock on
  `index.snap.lock` and start from the latest snapshot on disk, so concurrent runs never lose
  each other's changes. Readers never lock: each `serve` (one per agent) checks the file's
  length, mtime and inode before every call and loads it again when another process replaced it.
- **Bad files.** A snapshot that fails any check (magic, version, length, checksum, payload)
  reads as an empty index, so the next run indexes everything again and replaces it.

On this repository (361 files, 6,273 symbols, 28,283 edges, release build on Linux): indexing
takes 0.27 s, a run with nothing changed 19 ms; the snapshot is 8 MiB and loads in 45 ms
into about 24 MiB. Measure it with
`cargo test -p nex-context --release --lib -- --ignored --nocapture bench_index_this_repo`.

## Layout

See the module map at the top of [`src/lib.rs`](src/lib.rs). Languages are tree-sitter tags
queries (`src/lang/queries/*.scm`) plus a small `Language` implementation; tools, languages and
encoders each register from their own file.
