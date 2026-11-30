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

Every tool takes `limit`, `max_tokens` and `cursor` (pass a response's `next_cursor` back for the
next page) and `format`. `search_symbols`, `find_usages`, `get_callers`, `get_call_chain` and
`get_editing_context` are registered but not listed until they are written.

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
`react`) makes no edge. A name still ambiguous across modules is recorded at low confidence:
an edge to each of up to five candidates, sharing 0.4.

## Status

The compact wire format, tiktoken counting and the savings ledger (`nex-context savings`) are
still to come.

## Layout

See the module map at the top of [`src/lib.rs`](src/lib.rs). Languages are tree-sitter tags
queries (`src/lang/queries/*.scm`) plus a small `Language` implementation; tools, languages and
encoders each register from their own file.
