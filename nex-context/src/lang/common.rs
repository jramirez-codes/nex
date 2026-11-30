//! The extraction the [`Language`](crate::lang::Language) hooks use by default, and the node
//! helpers the language files share.

use tree_sitter::Node;

/// The longest signature kept, in characters (before the `…` that marks a cut).
const MAX_SIGNATURE_CHARS: usize = 200;

/// The source text of `node` (lossy UTF-8).
pub fn node_text(node: Node<'_>, src: &[u8]) -> String {
    String::from_utf8_lossy(&src[node.byte_range()]).into_owned()
}

/// `node`'s named children.
pub fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

/// The 1-based line `node` starts on.
pub fn line(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

/// Cut `sig` to [`MAX_SIGNATURE_CHARS`] characters, marking a cut with `…`.
pub fn cap_signature(sig: &mut String) {
    if let Some((cut, _)) = sig.char_indices().nth(MAX_SIGNATURE_CHARS) {
        sig.truncate(cut);
        sig.push('…');
    }
}

/// The declaration of `def` without its body: the source from `def`'s start to the start of its
/// `body` field child, trimmed, with runs of whitespace collapsed to one space.
pub fn signature(def: Node<'_>, src: &[u8]) -> String {
    let end = def.child_by_field_name("body").map_or(def.end_byte(), |body| body.start_byte());
    let text = String::from_utf8_lossy(src.get(def.start_byte()..end).unwrap_or_default());
    let mut sig = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(stripped) = sig.strip_suffix('{') {
        sig = stripped.trim_end().to_string();
    }
    cap_signature(&mut sig);
    sig
}

/// The comments directly above `def`, comment markers stripped.
pub fn doc_comment(def: Node<'_>, src: &[u8]) -> Option<String> {
    comments_above(def, src, |_| true)
}

/// The run of comments directly above `def` (looking past attributes and decorators, ending at a
/// blank line or any other code), keeping those whose text `keep` accepts, markers stripped.
/// `None` if nothing is left.
pub fn comments_above(def: Node<'_>, src: &[u8], keep: impl Fn(&str) -> bool) -> Option<String> {
    let mut parts = Vec::new();
    let mut next_row = def.start_position().row;
    let mut sibling = def.prev_sibling();
    while let Some(node) = sibling {
        let kind = node.kind();
        if kind.contains("comment") {
            if last_row(node) + 1 < next_row {
                break;
            }
            let text = String::from_utf8_lossy(src.get(node.byte_range()).unwrap_or_default());
            if keep(&text) {
                parts.push(strip_comment_markers(&text));
            }
        } else if !kind.contains("attribute") && !kind.contains("decorator") {
            break;
        }
        next_row = node.start_position().row;
        sibling = node.prev_sibling();
    }
    parts.reverse();
    let doc = parts.join("\n").trim().to_string();
    (!doc.is_empty()).then_some(doc)
}

/// The last row `node` has text on. Some grammars (Rust's doc comments) include the newline in
/// a comment, which puts its end at the start of the next row.
fn last_row(node: Node<'_>) -> usize {
    let (start, end) = (node.start_position(), node.end_position());
    if end.column == 0 && end.row > start.row { end.row - 1 } else { end.row }
}

/// One comment's text without its markers: from each line, the leading marker (and one space
/// after it), and from a block comment also its closing `*/`.
pub fn strip_comment_markers(text: &str) -> String {
    let text = text.trim();
    let (text, markers): (&str, &[&str]) =
        if text.starts_with("/*") { (text.strip_suffix("*/").unwrap_or(text), &["/**", "/*", "*"]) } else { (text, &["///", "//!", "//", "#"]) };
    let lines: Vec<&str> = text
        .lines()
        .map(|line| {
            let line = line.trim();
            match markers.iter().find_map(|m| line.strip_prefix(m)) {
                Some(rest) => rest.strip_prefix(' ').unwrap_or(rest),
                None => line,
            }
        })
        .collect();
    lines.join("\n").trim_matches('\n').to_string()
}

/// Test helpers shared by the language files.
#[cfg(test)]
pub mod test_support {
    use tree_sitter::Node;

    /// `src` parsed with `lang`'s grammar.
    pub fn parse(lang: &dyn crate::lang::Language, src: &str) -> tree_sitter::Tree {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&lang.grammar()).unwrap();
        parser.parse(src, None).unwrap()
    }

    /// The first node of kind `kind` under `node`, in source order (depth first).
    pub fn find<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
        if node.kind() == kind {
            return Some(node);
        }
        super::named_children(node).into_iter().find_map(|child| find(child, kind))
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{find, parse};
    use super::*;
    use crate::lang::rust::Rust;

    fn sig(src: &str, kind: &str) -> String {
        signature(find(parse(&Rust, src).root_node(), kind).unwrap(), src.as_bytes())
    }

    fn doc(src: &str, kind: &str) -> Option<String> {
        doc_comment(find(parse(&Rust, src).root_node(), kind).unwrap(), src.as_bytes())
    }

    #[test]
    fn node_helpers_read_text_children_and_lines() {
        let src = "// é\nfn f(a: u8, b: u8) {}";
        let tree = parse(&Rust, src);
        let parameters = find(tree.root_node(), "parameters").unwrap();
        assert_eq!(node_text(parameters, src.as_bytes()), "(a: u8, b: u8)");
        let children: Vec<_> = named_children(parameters).into_iter().map(|n| node_text(n, src.as_bytes())).collect();
        assert_eq!(children, ["a: u8", "b: u8"]);
        assert_eq!((line(tree.root_node()), line(parameters)), (1, 2));
    }

    #[test]
    fn cap_signature_cuts_only_what_is_too_long() {
        let mut short = "é".repeat(MAX_SIGNATURE_CHARS);
        cap_signature(&mut short);
        assert_eq!(short, "é".repeat(MAX_SIGNATURE_CHARS));
        let mut long = "é".repeat(MAX_SIGNATURE_CHARS + 1);
        cap_signature(&mut long);
        assert_eq!(long, format!("{short}…"));
    }

    #[test]
    fn signature_cuts_the_body() {
        assert_eq!(sig("pub fn new(src: &str) -> Self {\n    todo()\n}", "function_item"), "pub fn new(src: &str) -> Self");
        assert_eq!(sig("pub struct Config {\n    pub depth: usize,\n}", "struct_item"), "pub struct Config");
    }

    #[test]
    fn signature_keeps_a_bodyless_item_whole() {
        assert_eq!(sig("pub const MAX: usize = 8;", "const_item"), "pub const MAX: usize = 8;");
    }

    #[test]
    fn signature_collapses_whitespace() {
        let src = "pub fn f(\n    a: u8,\n\tb:   u8,\n) -> u8\n{\n    a\n}";
        assert_eq!(sig(src, "function_item"), "pub fn f( a: u8, b: u8, ) -> u8");
    }

    #[test]
    fn signature_is_capped_on_a_char_boundary() {
        let long = sig(&format!("pub const S: &str = \"{}\";", "é".repeat(300)), "const_item");
        assert_eq!(long.chars().count(), 201);
        assert!(long.ends_with("é…"));
    }

    #[test]
    fn doc_comment_joins_a_run_and_skips_attributes() {
        let src = "// One.\n// Two.\n#[inline]\nfn f() {}";
        assert_eq!(doc(src, "function_item").as_deref(), Some("One.\nTwo."));
        let src = "/// One.\n///\n/// Two.\n#[inline]\nfn f() {}";
        assert_eq!(doc(src, "function_item").as_deref(), Some("One.\n\nTwo."));
        let src = "/*\n * One.\n * Two.\n */\nfn f() {}";
        assert_eq!(doc(src, "function_item").as_deref(), Some("One.\nTwo."));
    }

    #[test]
    fn doc_comment_stops_at_a_blank_line() {
        assert_eq!(doc("// Far.\n\n// Near.\nfn f() {}", "function_item").as_deref(), Some("Near."));
        assert_eq!(doc("/// Far.\n\n/// Near.\nfn f() {}", "function_item").as_deref(), Some("Near."));
        assert_eq!(doc("/// Far.\n\nfn f() {}", "function_item"), None);
    }

    #[test]
    fn no_comment_is_no_doc() {
        assert_eq!(doc("struct S;\nfn f() {}", "function_item"), None);
    }
}
