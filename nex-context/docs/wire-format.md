# NCX1: the compact wire format

nex-context exists to save agents tokens, so its responses shouldn't spend them on syntax. JSON
repeats every key on every row and quotes and escapes every string. NCX1, modeled on gortex's
GCX1 format, names a table's columns once and sends code as it is. It is the default; a call
with `format: "json"` gets JSON instead. The encoder and decoder are `src/wire/compact.rs`.

## Sections

A response is a sequence of sections. Every line, including the last, ends with `\n`. Each
section starts with a header line: `NCX1`, then `key=value` pairs separated by single spaces.
The first pair is always `tool=<tool>`, the same in every header. Keys come in the order shown.

| Section | Header | What follows |
|---|---|---|
| Table | `NCX1 tool=<tool> table=<name> rows=<count> fields=<f1>,<f2>,…` | `count` row lines |
| Text | `NCX1 tool=<tool> text=<label> lang=<lang> bytes=<n>` | `n` raw bytes, then `\n` |
| Page | `NCX1 tool=<tool> next=<cursor> truncated=1` | nothing: it is last |
| Empty | `NCX1 tool=<tool>` | nothing: it is the whole response |

- There is one table or text section per block, in order.
- A **field** is the column name, then `:i` (integer), `:f` (float) or `:b` (boolean); a string
  column has no suffix. A table with no columns has an empty `fields=`, and its rows are empty
  lines.
- A **text** section leaves out `lang=` when there is no language. Its text is not escaped:
  `bytes` is its length in UTF-8 bytes, so it may hold anything, header lines included.
- The **page** line is sent only when there is a next page or something was cut. It leaves out
  `next=` or `truncated=1` when that one doesn't apply.
- The **empty** header is sent only when there are no blocks and no page line.

## Cells

A row is its cells joined by single tabs.

| Value | Written as |
|---|---|
| null | nothing |
| boolean | `1` or `0` |
| integer | decimal |
| float | the shortest form that reads back the same; `NaN`, `inf`, `-inf` |
| empty string | `\e` |
| any other string | CELL-escaped |

## Escaping

CELL escaping, for string cells. Everything else (`\r`, any Unicode) stays raw.

| Character | Written as |
|---|---|
| `\` | `\\` |
| tab | `\t` |
| newline | `\n` |

HEADER escaping, for every header value and column name, is CELL escaping plus:

| Character | Written as |
|---|---|
| space | `\s` |
| `,` | `\c` |
| `:` | `\k` |
| (an empty value) | `\e` |

`=` is not escaped: a pair splits at its first `=`. `\e` stands only for a whole value. Any other
`\x`, or a `\` at the end of a value, is an error.

So no escaped value holds a raw space, comma, colon, tab or newline. A reader can split a header
on spaces, `fields` on commas, a field at its last `:`, and a row on tabs, then unescape each
piece.

## Example

Two symbols (`lines` is an integer column, and the second symbol has no signature), a block of
Rust, and a page line. Here `→` is one tab character, and every line ends with `\n`:

```text
NCX1 tool=search table=symbols rows=2 fields=name,lines:i,signature
Parser::new→3→pub fn new(src: &str) -> Self
helper→12→
NCX1 tool=search text=src/util.rs\k1-3\shelper lang=rust bytes=43
pub fn helper() -> usize {
    "\t".len()
}
NCX1 tool=search next=2 truncated=1
```

The label is `src/util.rs:1-3 helper`, header-escaped. The 43 bytes run from `pub` through the
closing `}`; the `\t` in the code is the two characters of the source, sent untouched. The `\n`
after the `}` ends the section and isn't counted. `helper→12→` ends in a tab: its last cell is
null.

## Round trip

`decode` reads a response back into the tool name and the result. For any result whose cells are
null or match their column's type, and whose floats are not NaN, decoding the encoded text gives
back the same tool and result, except `files`. `files` lists what the response stands in for, for
the savings ledger; it is not sent, so it decodes as empty. Malformed input is an error that names
the line.
