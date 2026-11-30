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

## Status

Rust is indexed fully. TypeScript/JavaScript, Python and Go are registered with their grammars
but have no tags queries yet, so their files are listed without symbols. The compact wire
format, tiktoken counting and the savings ledger (`nex-context savings`) are still to come.

## Layout

See the module map at the top of [`src/lib.rs`](src/lib.rs). Languages are tree-sitter tags
queries (`src/lang/queries/*.scm`) plus a small `Language` implementation; tools, languages and
encoders each register from their own file.
