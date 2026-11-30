//! Rust.

use crate::lang::{Language, common};

pub struct Rust;

/// This file's languages, for the registry.
pub fn languages() -> Vec<Box<dyn Language>> {
    vec![Box::new(Rust)]
}

impl Language for Rust {
    fn id(&self) -> &'static str {
        "rust"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_rust::LANGUAGE.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/rust.scm")
    }

    fn doc(&self, def: tree_sitter::Node<'_>, src: &[u8]) -> Option<String> {
        outer_doc(def, src)
    }
}

/// Only outer doc comments (`///`, `/** */`) document an item; plain comments among them are
/// passed over.
fn outer_doc(def: tree_sitter::Node<'_>, src: &[u8]) -> Option<String> {
    common::comments_above(def, src, |text| {
        (text.starts_with("///") && !text.starts_with("////")) || (text.starts_with("/**") && !text.starts_with("/***"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The doc of the function in `src`.
    fn doc(src: &str) -> Option<String> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Rust.grammar()).unwrap();
        let tree = parser.parse(src, None).unwrap();
        let root = tree.root_node();
        let mut cursor = root.walk();
        let def = root.children(&mut cursor).find(|n| n.kind() == "function_item").unwrap();
        Rust.doc(def, src.as_bytes())
    }

    #[test]
    fn line_doc_comments_count() {
        assert_eq!(doc("/// One.\n/// Two.\nfn f() {}").as_deref(), Some("One.\nTwo."));
    }

    #[test]
    fn plain_and_four_slash_comments_do_not() {
        assert_eq!(doc("// Plain.\nfn f() {}"), None);
        assert_eq!(doc("//// Rule.\nfn f() {}"), None);
        assert_eq!(doc("//! Inner.\nfn f() {}"), None);
        assert_eq!(doc("/* Plain. */\nfn f() {}"), None);
        assert_eq!(doc("/*** Rule. */\nfn f() {}"), None);
        assert_eq!(doc("/// Doc.\n// Plain.\nfn f() {}").as_deref(), Some("Doc."));
    }

    #[test]
    fn block_doc_comments_count() {
        assert_eq!(doc("/** Block. */\nfn f() {}").as_deref(), Some("Block."));
    }

    #[test]
    fn attributes_between_doc_and_item_are_skipped() {
        assert_eq!(doc("/// Doc.\n#[inline]\n#[must_use]\nfn f() {}").as_deref(), Some("Doc."));
    }
}
