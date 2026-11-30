//! The extraction the [`Language`](crate::lang::Language) hooks use by default.

/// The declaration of `def` without its body: the source from `def`'s start to the start of its
/// `body` field child, trimmed, with runs of whitespace collapsed to one space.
///
/// STUB: returns `def`'s first line until the indexing change fills this in.
pub fn signature(def: tree_sitter::Node<'_>, src: &[u8]) -> String {
    let text = def.utf8_text(src).unwrap_or_default();
    text.lines().next().unwrap_or_default().trim().to_string()
}

/// The comments directly above `def`, comment markers stripped.
///
/// STUB: returns `None` until the indexing change fills this in.
pub fn doc_comment(_def: tree_sitter::Node<'_>, _src: &[u8]) -> Option<String> {
    None
}
