//! NCX1, the compact encoder: each table a header line and tab-separated rows, each text block
//! a header line and its raw text. See `nex-context/docs/wire-format.md`.

use crate::wire::{Block, Cell, ColType, Column, Encoder, Table, TextBlock, ToolResult};

/// What every header line starts with, before the tool name.
const PREFIX: &str = "NCX1 tool=";

pub struct CompactEncoder;

impl Encoder for CompactEncoder {
    fn name(&self) -> &'static str {
        "compact"
    }

    /// A section per block, then a page line when there is a cursor or something was cut.
    /// `files` is not sent.
    fn encode(&self, tool: &str, result: &ToolResult) -> String {
        let mut out = String::new();
        for block in &result.blocks {
            match block {
                Block::Table(t) => push_table(&mut out, tool, t),
                Block::Text(t) => push_text(&mut out, tool, t),
            }
        }
        let paged = result.next_cursor.is_some() || result.truncated;
        if paged {
            push_tool(&mut out, tool);
            if let Some(cursor) = &result.next_cursor {
                out.push_str(" next=");
                escape_header(cursor, &mut out);
            }
            if result.truncated {
                out.push_str(" truncated=1");
            }
            out.push('\n');
        }
        // So the decoder always learns the tool.
        if out.is_empty() {
            push_tool(&mut out, tool);
            out.push('\n');
        }
        out
    }
}

/// The start of a header line.
fn push_tool(out: &mut String, tool: &str) {
    out.push_str(PREFIX);
    escape_header(tool, out);
}

fn push_table(out: &mut String, tool: &str, table: &Table) {
    push_tool(out, tool);
    out.push_str(" table=");
    escape_header(&table.name, out);
    out.push_str(&format!(" rows={} fields=", table.rows.len()));
    for (i, column) in table.columns.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        escape_header(&column.name, out);
        out.push_str(match column.ty {
            ColType::Str => "",
            ColType::Int => ":i",
            ColType::Float => ":f",
            ColType::Bool => ":b",
        });
    }
    out.push('\n');
    for row in &table.rows {
        for (i, cell) in row.iter().enumerate() {
            if i > 0 {
                out.push('\t');
            }
            push_cell(out, cell);
        }
        out.push('\n');
    }
}

fn push_text(out: &mut String, tool: &str, block: &TextBlock) {
    push_tool(out, tool);
    out.push_str(" text=");
    escape_header(&block.label, out);
    if let Some(lang) = &block.lang {
        out.push_str(" lang=");
        escape_header(lang, out);
    }
    out.push_str(&format!(" bytes={}\n", block.text.len()));
    out.push_str(&block.text);
    out.push('\n');
}

fn push_cell(out: &mut String, cell: &Cell) {
    match cell {
        Cell::Null => {}
        Cell::Bool(b) => out.push(if *b { '1' } else { '0' }),
        Cell::Int(n) => out.push_str(&n.to_string()),
        // The shorter of plain and exponent form (`1e300`, not 301 digits); both read back.
        Cell::Float(f) => {
            let (plain, debug) = (f.to_string(), format!("{f:?}"));
            out.push_str(if debug.len() < plain.len() { &debug } else { &plain });
        }
        // An empty cell is Null, so the empty string needs a mark of its own.
        Cell::Str(s) if s.is_empty() => out.push_str("\\e"),
        Cell::Str(s) => escape_cell(s, out),
    }
}

/// CELL escaping: only what would break a row apart, and the escape itself.
fn escape_cell(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
}

/// HEADER escaping: CELL escaping plus what separates a header's parts; empty is `\e`.
fn escape_header(s: &str, out: &mut String) {
    if s.is_empty() {
        out.push_str("\\e");
    }
    let mut buf = [0; 4];
    for c in s.chars() {
        match c {
            ' ' => out.push_str("\\s"),
            ',' => out.push_str("\\c"),
            ':' => out.push_str("\\k"),
            c => escape_cell(c.encode_utf8(&mut buf), out),
        }
    }
}

/// Undo either escaping.
fn unescape(s: &str) -> Result<String, String> {
    if s == "\\e" {
        return Ok(String::new());
    }
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next() {
            Some('\\') => '\\',
            Some('t') => '\t',
            Some('n') => '\n',
            Some('s') => ' ',
            Some('c') => ',',
            Some('k') => ':',
            Some(other) => return Err(format!("unknown escape \\{other}")),
            None => return Err("trailing \\".to_string()),
        });
    }
    Ok(out)
}

/// Where decoding has got to in the input.
struct Cursor<'a> {
    text: &'a str,
    /// Byte offset of what is next.
    pos: usize,
    /// 1-based number of the line at `pos`.
    line: usize,
}

impl<'a> Cursor<'a> {
    fn at_end(&self) -> bool {
        self.pos >= self.text.len()
    }

    /// The next line, without its `\n`.
    fn next_line(&mut self) -> Result<&'a str, String> {
        let rest = self.text.get(self.pos..).unwrap_or_default();
        if rest.is_empty() {
            return Err(at(self.line, "unexpected end of input"));
        }
        let (line, _) = rest.split_once('\n').ok_or_else(|| at(self.line, "line does not end with a newline"))?;
        self.pos += line.len() + 1;
        self.line += 1;
        Ok(line)
    }

    /// Exactly `len` bytes of raw text and the `\n` after them.
    fn next_raw(&mut self, len: usize) -> Result<&'a str, String> {
        let rest = self.text.get(self.pos..).unwrap_or_default();
        if len > rest.len() {
            return Err(at(self.line, &format!("text needs {len} bytes but {} are left", rest.len())));
        }
        let raw = rest.get(..len).ok_or_else(|| at(self.line, "bytes ends inside a character"))?;
        let newlines = raw.matches('\n').count();
        if !rest.get(len..).is_some_and(|after| after.starts_with('\n')) {
            return Err(at(self.line + newlines, "no newline after the text"));
        }
        self.pos += len + 1;
        self.line += newlines + 1;
        Ok(raw)
    }
}

/// An error message that says which line is wrong.
fn at(line: usize, what: &str) -> String {
    format!("line {line}: {what}")
}

/// [`unescape`], with the line number on its error.
fn unescape_at(s: &str, line: usize) -> Result<String, String> {
    unescape(s).map_err(|e| at(line, &e))
}

/// A header value, which is never written empty.
fn header_value(s: &str, line: usize) -> Result<String, String> {
    if s.is_empty() {
        return Err(at(line, "empty value"));
    }
    unescape_at(s, line)
}

fn parse_count(s: &str, key: &str, line: usize) -> Result<usize, String> {
    s.parse().map_err(|_| at(line, &format!("bad number in {key}={s}")))
}

/// The columns a `fields` value names.
fn parse_fields(fields: &str, line: usize) -> Result<Vec<Column>, String> {
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    fields
        .split(',')
        .map(|field| {
            let (name, ty) = match field.rsplit_once(':') {
                None => (field, ColType::Str),
                Some((name, "i")) => (name, ColType::Int),
                Some((name, "f")) => (name, ColType::Float),
                Some((name, "b")) => (name, ColType::Bool),
                Some((_, other)) => return Err(at(line, &format!("unknown column type {other}"))),
            };
            if name.contains(':') {
                return Err(at(line, &format!("unescaped : in field {field}")));
            }
            Ok(Column { name: header_value(name, line)?, ty })
        })
        .collect()
}

fn parse_cell(piece: &str, ty: ColType, line: usize) -> Result<Cell, String> {
    if piece.is_empty() {
        return Ok(Cell::Null);
    }
    let bad = |what: &str| at(line, &format!("bad {what} cell {piece:?}"));
    match ty {
        ColType::Str => unescape_at(piece, line).map(Cell::Str),
        ColType::Int => piece.parse().map(Cell::Int).map_err(|_| bad("int")),
        ColType::Float => piece.parse().map(Cell::Float).map_err(|_| bad("float")),
        ColType::Bool => match piece {
            "1" => Ok(Cell::Bool(true)),
            "0" => Ok(Cell::Bool(false)),
            _ => Err(bad("bool")),
        },
    }
}

/// The `count` row lines of a table with `columns`.
fn parse_rows(cursor: &mut Cursor<'_>, columns: &[Column], count: usize) -> Result<Vec<Vec<Cell>>, String> {
    // `count` is not trusted with an allocation: each row has to be there.
    let mut rows = Vec::new();
    for _ in 0..count {
        let number = cursor.line;
        let line = cursor.next_line()?;
        // Without columns a row is an empty line, not one empty piece.
        let pieces: Vec<&str> = if columns.is_empty() && line.is_empty() { Vec::new() } else { line.split('\t').collect() };
        if pieces.len() != columns.len() {
            return Err(at(number, &format!("row has {} cells, expected {}", pieces.len(), columns.len())));
        }
        rows.push(pieces.iter().zip(columns).map(|(piece, column)| parse_cell(piece, column.ty, number)).collect::<Result<_, _>>()?);
    }
    Ok(rows)
}

/// Parse NCX1 text back into the tool name and the result it encodes (`files`, which is not
/// sent, comes back empty). Err says what is malformed and where.
pub fn decode(text: &str) -> Result<(String, ToolResult), String> {
    let mut cursor = Cursor { text, pos: 0, line: 1 };
    let mut tool: Option<String> = None;
    let mut result = ToolResult::default();
    loop {
        let number = cursor.line;
        let header = cursor.next_line()?;
        let values = header.strip_prefix(PREFIX).ok_or_else(|| at(number, "header does not start with NCX1 tool="))?;
        let mut parts = values.split(' ');
        let name = header_value(parts.next().unwrap_or_default(), number)?;
        if tool.as_ref().is_some_and(|t| *t != name) {
            return Err(at(number, "headers name different tools"));
        }
        let first = tool.is_none();
        tool = Some(name);
        let pairs = parts
            .map(|part| part.split_once('=').ok_or_else(|| at(number, &format!("expected key=value, got {part:?}"))))
            .collect::<Result<Vec<_>, _>>()?;
        // Each kind of section has its keys, in the order the encoder writes them.
        let page = match pairs.as_slice() {
            [("table", table), ("rows", count), ("fields", fields)] => {
                let name = header_value(table, number)?;
                let count = parse_count(count, "rows", number)?;
                let columns = parse_fields(fields, number)?;
                let rows = parse_rows(&mut cursor, &columns, count)?;
                result.blocks.push(Block::Table(Table { name, columns, rows }));
                None
            }
            [("text", label), middle @ .., ("bytes", len)] => {
                let lang = match middle {
                    [] => None,
                    [("lang", lang)] => Some(header_value(lang, number)?),
                    _ => return Err(at(number, "unknown key in a text header")),
                };
                let label = header_value(label, number)?;
                let text = cursor.next_raw(parse_count(len, "bytes", number)?)?.to_string();
                result.blocks.push(Block::Text(TextBlock { label, lang, text }));
                None
            }
            [("next", next), ("truncated", flag)] => Some((Some(*next), Some(*flag))),
            [("next", next)] => Some((Some(*next), None)),
            [("truncated", flag)] => Some((None, Some(*flag))),
            // A bare header is only the whole of an empty result.
            [] if first && cursor.at_end() => None,
            _ => return Err(at(number, "unknown or missing keys in header")),
        };
        if let Some((next, flag)) = page {
            result.next_cursor = next.map(|n| header_value(n, number)).transpose()?;
            if let Some(flag) = flag {
                if flag != "1" {
                    return Err(at(number, "truncated must be 1"));
                }
                result.truncated = true;
            }
            if !cursor.at_end() {
                return Err(at(cursor.line, "content after the page line"));
            }
        }
        if cursor.at_end() {
            break;
        }
    }
    Ok((tool.unwrap_or_default(), result))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::json::JsonEncoder;

    fn text_block(label: &str, lang: Option<&str>, text: &str) -> Block {
        Block::Text(TextBlock { label: label.into(), lang: lang.map(Into::into), text: text.into() })
    }

    fn assert_round_trip(tool: &str, result: &ToolResult) {
        let encoded = CompactEncoder.encode(tool, result);
        let expected = ToolResult { files: Vec::new(), ..result.clone() };
        assert_eq!(decode(&encoded), Ok((tool.to_string(), expected)), "encoded:\n{encoded:?}");
    }

    #[test]
    fn floats_are_written_short() {
        let mut out = String::new();
        push_cell(&mut out, &Cell::Float(1e300));
        assert_eq!(out, "1e300");
        out.clear();
        push_cell(&mut out, &Cell::Float(0.25));
        assert_eq!(out, "0.25");
    }

    #[test]
    fn encodes_a_table() {
        let mut t = Table::new("t", &[("s", ColType::Str), ("i", ColType::Int), ("f", ColType::Float), ("b", ColType::Bool)]);
        t.push(vec!["x".into(), 7i64.into(), Cell::Float(1.5), true.into()]);
        t.push(vec![Cell::Null, (-1i64).into(), Cell::Float(2.0), false.into()]);
        t.push(vec!["".into(), Cell::Null, Cell::Null, Cell::Null]);
        t.push(vec!["a\tb\nc\\d\r e,f:g".into(), 0i64.into(), Cell::Float(0.1), true.into()]);
        let result = ToolResult { blocks: vec![Block::Table(t)], ..ToolResult::default() };
        assert_eq!(
            CompactEncoder.encode("tool", &result),
            "NCX1 tool=tool table=t rows=4 fields=s,i:i,f:f,b:b\nx\t7\t1.5\t1\n\t-1\t2\t0\n\\e\t\t\t\na\\tb\\nc\\\\d\r e,f:g\t0\t0.1\t1\n"
        );
        assert_round_trip("tool", &result);
    }

    #[test]
    fn encodes_text_and_page() {
        let result = ToolResult {
            blocks: vec![text_block("a.rs", Some("rust"), "fn a() {}\n"), text_block("notes", None, "hi")],
            next_cursor: Some("10".into()),
            truncated: true,
            files: vec!["a.rs".into()],
        };
        assert_eq!(
            CompactEncoder.encode("t", &result),
            "NCX1 tool=t text=a.rs lang=rust bytes=10\nfn a() {}\n\nNCX1 tool=t text=notes bytes=2\nhi\nNCX1 tool=t next=10 truncated=1\n"
        );
        assert_round_trip("t", &result);
        let next = ToolResult { next_cursor: Some("10".into()), ..ToolResult::default() };
        assert_eq!(CompactEncoder.encode("t", &next), "NCX1 tool=t next=10\n");
        assert_round_trip("t", &next);
        let cut = ToolResult { truncated: true, ..ToolResult::default() };
        assert_eq!(CompactEncoder.encode("t", &cut), "NCX1 tool=t truncated=1\n");
        assert_round_trip("t", &cut);
        assert_eq!(CompactEncoder.encode("t", &ToolResult::default()), "NCX1 tool=t\n");
        assert_round_trip("t", &ToolResult::default());
    }

    #[test]
    fn header_escaping() {
        let columns = [("a b", ColType::Str), ("c,d", ColType::Int), ("e:i", ColType::Str), ("f=g", ColType::Float), ("h\\", ColType::Bool)];
        let mut t = Table::new("x y,z:=\\", &columns);
        t.push(vec![Cell::Null; 5]);
        let empty = Table::new("", &[("", ColType::Str), ("", ColType::Int)]);
        let mut no_columns = Table::new("n", &[]);
        no_columns.push(Vec::new());
        let result = ToolResult {
            blocks: vec![Block::Table(t), Block::Table(empty), Block::Table(no_columns), text_block("", Some(""), "")],
            next_cursor: Some(String::new()),
            ..ToolResult::default()
        };
        let tool = "to ol,:=\\\t\n";
        let head = "NCX1 tool=to\\sol\\c\\k=\\\\\\t\\n";
        let expected = [
            format!("{head} table=x\\sy\\cz\\k=\\\\ rows=1 fields=a\\sb,c\\cd:i,e\\ki,f=g:f,h\\\\:b\n\t\t\t\t\n"),
            format!("{head} table=\\e rows=0 fields=\\e,\\e:i\n"),
            format!("{head} table=n rows=1 fields=\n\n"),
            format!("{head} text=\\e lang=\\e bytes=0\n\n"),
            format!("{head} next=\\e\n"),
        ]
        .concat();
        assert_eq!(CompactEncoder.encode(tool, &result), expected);
        assert_round_trip(tool, &result);
        assert_eq!(CompactEncoder.encode("", &ToolResult::default()), "NCX1 tool=\\e\n");
        assert_round_trip("", &ToolResult::default());
    }

    #[test]
    fn text_is_raw() {
        let text = "a\nNCX1 tool=x table=y rows=0 fields=\n\tb \\\\ \r\n";
        let result = ToolResult { blocks: vec![text_block("l", None, text), text_block("m", None, "é")], ..ToolResult::default() };
        assert!(CompactEncoder.encode("t", &result).contains(text));
        assert_round_trip("t", &result);
    }

    #[test]
    fn decode_rejects() {
        for input in [
            "",
            "\n",
            "tool=t\n",
            "NCX1 table=y rows=0 fields=\n",
            "NCX1 tool=t",
            "NCX1 tool=\n",
            "NCX1 tool=a table=y rows=0 fields=\nNCX1 tool=b table=y rows=0 fields=\n",
            "NCX1 tool=t table=y rows=2 fields=a\nx\n",
            "NCX1 tool=t table=y rows=18446744073709551615 fields=\n\n",
            "NCX1 tool=t table=y rows=x fields=a\n",
            "NCX1 tool=t table=y rows=1 fields=a,b\nx\n",
            "NCX1 tool=t table=y rows=1 fields=a\nx\ty\n",
            "NCX1 tool=t table=y rows=1 fields=\nx\n",
            "NCX1 tool=t table=y rows=1 fields=a:i\nx\n",
            "NCX1 tool=t table=y rows=1 fields=a:f\nx\n",
            "NCX1 tool=t table=y rows=1 fields=a:b\n2\n",
            "NCX1 tool=t table=y rows=0 fields=a:z\n",
            "NCX1 tool=t table=y rows=0 fields=a:b:i\n",
            "NCX1 tool=t table=y rows=0 fields=a,,b\n",
            "NCX1 tool=t table=y rows=1 fields=a\n\\q\n",
            "NCX1 tool=t table=y rows=1 fields=a\nx\\\n",
            "NCX1 tool=t table=y rows=1 fields=a\nx\\e\n",
            "NCX1 tool=t table=y rows=1 fields=a\nx",
            "NCX1 tool=t table=y fields=a\n",
            "NCX1 tool=t text=l bytes=9\nabc\n",
            "NCX1 tool=t text=l bytes=18446744073709551615\nabc\n",
            "NCX1 tool=t text=l bytes=3\nabc",
            "NCX1 tool=t text=l bytes=2\nabc\n",
            "NCX1 tool=t text=l bytes=1\né\n",
            "NCX1 tool=t text=l bytes=-1\n\n",
            "NCX1 tool=t text=l size=1 bytes=1\na\n",
            "NCX1 tool=t color=red\n",
            "NCX1 tool=t  next=1\n",
            "NCX1 tool=t next=1\nNCX1 tool=t table=y rows=0 fields=\n",
            "NCX1 tool=t truncated=1\n\n",
            "NCX1 tool=t truncated=0\n",
            "NCX1 tool=t\nNCX1 tool=t\n",
            "NCX1 tool=t table=y rows=0 fields=\nNCX1 tool=t\n",
        ] {
            let error = decode(input).expect_err(input);
            assert!(error.starts_with("line "), "{input:?}: {error}");
        }
    }

    #[test]
    fn errors_name_the_line() {
        let error = decode("NCX1 tool=t text=l bytes=3\na\nb\nNCX1 tool=t table=y rows=1 fields=n:i\nx\n").unwrap_err();
        assert!(error.starts_with("line 5: "), "{error}");
    }

    /// xorshift64: the same cases on every run.
    struct Rng(u64);

    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % n
        }

        fn flag(&mut self) -> bool {
            self.below(2) == 0
        }

        fn pick<T: Copy>(&mut self, from: &[T]) -> T {
            from[self.below(from.len() as u64) as usize]
        }

        fn string(&mut self) -> String {
            const PIECES: [&str; 17] =
                ["", "a", "Parser::new", " ", ",", ":", "=", "\\", "\\e", "\t", "\n", "\r", "é", "日本", "🦀", "NCX1 ", "rows=3"];
            (0..self.below(5)).map(|_| self.pick(&PIECES)).collect()
        }

        fn cell(&mut self, ty: ColType) -> Cell {
            if self.below(5) == 0 {
                return Cell::Null;
            }
            match ty {
                ColType::Str => Cell::Str(self.string()),
                ColType::Int => Cell::Int(self.pick(&[0, 1, -1, 42, i64::MIN, i64::MAX])),
                ColType::Float => Cell::Float(self.pick(&[0.0, -1.5, 1e300, 1e-300, 0.1, f64::INFINITY, f64::NEG_INFINITY])),
                ColType::Bool => Cell::Bool(self.flag()),
            }
        }

        fn table(&mut self) -> Table {
            let name = self.string();
            let columns: Vec<Column> = (0..self.below(6))
                .map(|_| Column { name: self.string(), ty: self.pick(&[ColType::Str, ColType::Int, ColType::Float, ColType::Bool]) })
                .collect();
            let rows = (0..self.below(6)).map(|_| columns.iter().map(|c| self.cell(c.ty)).collect()).collect();
            Table { name, columns, rows }
        }

        fn block(&mut self) -> Block {
            if self.flag() {
                return Block::Table(self.table());
            }
            let label = self.string();
            let lang = self.flag().then(|| self.string());
            Block::Text(TextBlock { label, lang, text: self.string() })
        }

        fn result(&mut self) -> ToolResult {
            ToolResult {
                blocks: (0..self.below(5)).map(|_| self.block()).collect(),
                next_cursor: self.flag().then(|| self.string()),
                truncated: self.flag(),
                files: (0..=self.below(3)).map(|i| format!("f{i}.rs")).collect(),
            }
        }
    }

    #[test]
    fn round_trip_property() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        for _ in 0..2000 {
            let tool = rng.string();
            let result = rng.result();
            assert_round_trip(&tool, &result);
            // Cut short anywhere, it must be refused or read, never panic.
            let encoded = CompactEncoder.encode(&tool, &result);
            let cut = rng.below(encoded.len() as u64) as usize;
            if let Some(prefix) = encoded.get(..cut) {
                let _ = decode(prefix);
            }
        }
    }

    #[test]
    fn fewer_chars_than_json() {
        let columns = [("kind", ColType::Str), ("name", ColType::Str), ("file", ColType::Str), ("lines", ColType::Str), ("signature", ColType::Str)];
        let mut t = Table::new("symbols", &columns);
        for i in 0..20 {
            t.push(vec![
                "function".into(),
                format!("parse_item_{i}").into(),
                "src/parser.rs".into(),
                format!("{}-{}", i * 10 + 1, i * 10 + 8).into(),
                format!("pub fn parse_item_{i}(src: &str) -> Option<Item>").into(),
            ]);
        }
        let result = ToolResult { blocks: vec![Block::Table(t)], ..ToolResult::default() };
        let compact = CompactEncoder.encode("get_file_summary", &result).chars().count();
        let json = JsonEncoder.encode("get_file_summary", &result).chars().count();
        assert!(compact * 5 <= json * 4, "compact {compact}, json {json}");
    }
}
