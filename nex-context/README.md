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
it never shows in `git status`. Files `.gitignore` hides are not indexed. A file edited or
deleted while `serve` runs is brought up to date the moment a tool reads or lists it, so answers
always match the files on disk. A file created while it runs is indexed when a tool asks for it
by path; until then it is missing from the outline and from searches by name (the next `serve`
or `nex-context index` picks it up). An index of an older schema is rebuilt. `serve` started
outside any git repository without `--root` indexes nothing and answers every tool call with an
error saying so. `file` arguments may be repository-relative or absolute.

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

## Layout

See the module map at the top of [`src/lib.rs`](src/lib.rs). Languages are tree-sitter tags
queries (`src/lang/queries/*.scm`) plus a small `Language` implementation; tools, languages and
encoders each register from their own file.
