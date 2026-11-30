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
it never shows in `git status`. Files `.gitignore` hides are not indexed. A file edited or
deleted while `serve` runs is brought up to date the moment a tool reads or lists it, so answers
always match the files on disk. A file created while it runs is indexed when a tool asks for it
by path; until then it is missing from the outline and from searches by name (the next `serve`
or `nex-context index` picks it up). A corrupt index, or one of an older format, is rebuilt.
`serve` started outside any git repository without `--root` indexes nothing and answers every
tool call with an error saying so. `file` arguments may be repository-relative or absolute.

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
| `search_symbols` | symbols by name, best match first: exact, prefix, substring, camelCase/snake_case subwords; filter by `kind` and `path` |
| `find_usages` | every reference to a symbol: file, line and the enclosing symbol's signature, most certain first |
| `get_callers` | the call sites of a function or method, the same way |
| `get_call_chain` | what a symbol calls (or, `direction: callers`, what calls it) transitively, to `depth` 3 (max 6), as an edge table with cycles marked |
| `get_editing_context` | what you need to edit a symbol in one call: its source plus the signatures of its callers, callees and the types it uses |

Every tool takes `limit`, `max_tokens` and `cursor` (pass a response's `next_cursor` back for the
next page) and `format`, and says when it cut its answer short (`truncated`). Tools that take a
symbol accept its `id` (from another tool) or a `name`, narrowed by `file`; a name that matches
several symbols is an error listing their ids. Answers are signatures and lines, never other
symbols' bodies. The outline's cursor holds its place while files are reindexed between pages.

## Languages

| Language | Files | Symbols | Imports resolved |
| --- | --- | --- | --- |
| Rust | `.rs` | functions, methods, structs, enums, unions, traits, impls, type aliases, consts, statics, macros, inline modules | `use` trees (`self`, `super`, `crate`, aliases, globs) and `mod` paths |
| TypeScript, TSX, JavaScript | `.ts` `.mts` `.cts` `.tsx` `.js` `.mjs` `.cjs` `.jsx` | functions (including arrow functions bound to a name), classes, methods, interfaces, type aliases, enums, module-level consts and variables | `import` (default, named, namespace) and `require`, for relative paths |
| Python | `.py` `.pyi` | functions, classes, methods, module-level constants, variables and type aliases | `import` and `from … import`, absolute and relative |
| Go | `.go` | functions, methods (named `Type.Method` by their receiver), structs, interfaces and their methods, type aliases, consts, package-level vars | package imports, by the directory the import path ends in |

Signatures never include bodies; docs are the language's own (Rust `///`, JSDoc, Python
docstrings, Go doc comments). A file with syntax errors still gives the symbols that parse.

References (calls, types named, implementations) are resolved across files through each file's
imports first. Every edge has a confidence that says how its target was found: 1.0 through an
import (or a path naming the module), 0.95 a qualified name, 0.9 the same file, 0.85 a glob
import, 0.8 the same module (a Go package), 0.75 a module named by the qualifier, 0.6 the only
symbol of that name. A name imported from a module outside the repository (`os`, `fmt`,
`react`) makes no edge; one a repository module re-exports from another (a TS barrel, a
package's `__init__.py`) falls through to the steps after the import. Names never resolve across
languages (TypeScript, TSX and JavaScript count as one). A name still ambiguous across modules
is recorded at low confidence: an edge to each of up to five candidates, sharing 0.4.

## Status

The compact wire format, tiktoken counting and the savings ledger (`nex-context savings`) are
still to come.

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
