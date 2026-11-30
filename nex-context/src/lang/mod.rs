//! Languages: each is a tree-sitter grammar plus a tags query (`queries/<id>.scm`) and a small
//! [`Language`] implementation, not a hand-written AST walker, so adding one is a grammar, a
//! query file and a few lines.
//!
//! ```text
//! lang/
//!   mod.rs      trait Language and the registry (Languages)
//!   common.rs   the default signature and doc-comment extraction the trait's hooks use
//!   rust.rs     Rust
//!   ts.rs       TypeScript, TSX, JavaScript
//!   python.rs   Python
//!   go.rs       Go
//!   queries/    the tags queries, one per language
//! ```
//!
//! A tags query names definitions `@definition.<kind>` (a [`NodeKind`](crate::model::NodeKind)
//! name such as `function` or `type_alias`) with their name captured as `@name`, and references
//! `@reference.<kind>` (`call`, `type`, `implementation`) with the referenced name as `@name`
//! and, optionally, its qualifier as `@qualifier`.

pub mod common;
pub mod go;
pub mod python;
pub mod rust;
pub mod ts;

use std::path::Path;

/// One programming language the indexer understands.
pub trait Language: Send + Sync {
    /// A short stable id, stored in the index: `"rust"`.
    fn id(&self) -> &'static str;
    /// File extensions without the dot: `["rs"]`.
    fn extensions(&self) -> &'static [&'static str];
    /// The tree-sitter grammar.
    fn grammar(&self) -> tree_sitter::Language;
    /// The tags query (see the module docs for its captures).
    fn tags_query(&self) -> &'static str;

    /// What joins scopes in a qualified name: `Parser::new` in Rust, `Parser.new` in Python.
    fn scope_separator(&self) -> &'static str {
        "::"
    }

    /// The declaration of definition node `def` without its body.
    fn signature(&self, def: tree_sitter::Node<'_>, src: &[u8]) -> String {
        common::signature(def, src)
    }

    /// The doc comment of definition node `def`, comment markers stripped.
    fn doc(&self, def: tree_sitter::Node<'_>, src: &[u8]) -> Option<String> {
        common::doc_comment(def, src)
    }
}

/// The registry of languages. Each language file exports `languages()`; this lists them.
pub struct Languages {
    langs: Vec<Box<dyn Language>>,
}

impl Languages {
    /// Every language nex-context knows.
    pub fn all() -> Self {
        let mut langs = Vec::new();
        langs.extend(rust::languages());
        langs.extend(ts::languages());
        langs.extend(python::languages());
        langs.extend(go::languages());
        Languages { langs }
    }

    /// Only the given languages (for tests).
    pub fn from_vec(langs: Vec<Box<dyn Language>>) -> Self {
        Languages { langs }
    }

    /// The language for a file, by its extension.
    pub fn for_path(&self, path: &Path) -> Option<&dyn Language> {
        let ext = path.extension()?.to_str()?;
        self.langs.iter().map(|l| l.as_ref()).find(|l| l.extensions().contains(&ext))
    }

    /// The language with id `id`.
    pub fn get(&self, id: &str) -> Option<&dyn Language> {
        self.langs.iter().map(|l| l.as_ref()).find(|l| l.id() == id)
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Language> {
        self.langs.iter().map(|l| l.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_registered_query_compiles() {
        for lang in Languages::all().iter() {
            let grammar = lang.grammar();
            if let Err(e) = tree_sitter::Query::new(&grammar, lang.tags_query()) {
                panic!("{}: {e}", lang.id());
            }
        }
    }

    #[test]
    fn languages_are_found_by_extension() {
        let langs = Languages::all();
        assert_eq!(langs.for_path(Path::new("src/main.rs")).map(|l| l.id()), Some("rust"));
        assert!(langs.for_path(Path::new("README.md")).is_none());
        assert!(langs.for_path(Path::new("Makefile")).is_none());
    }
}
