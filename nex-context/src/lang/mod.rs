//! Languages: each is a tree-sitter grammar plus a tags query (`queries/<id>.scm`) and a small
//! [`Language`] implementation, not a hand-written AST walker, so adding one is a grammar, a
//! query file and a few lines.
//!
//! ```text
//! lang/
//!   mod.rs      trait Language and the registry (Languages)
//!   common.rs   the default signature and doc-comment extraction the trait's hooks use, and
//!               the node and test helpers the language files share
//!   modules.rs  FileSet (with the Go modules) and path helpers, for the module_files hook
//!   rust.rs     Rust
//!   ts.rs       TypeScript, TSX, JavaScript (one type, JsLike)
//!   python.rs   Python
//!   go.rs       Go
//!   queries/    the tags queries, one per language
//! ```
//!
//! A tags query names definitions `@definition.<kind>` (a [`NodeKind`](crate::model::NodeKind)
//! name such as `function` or `type_alias`) with their name captured as `@name`, and references
//! `@reference.<kind>` (`call`, `type`, `implementation`) with the referenced name as `@name`
//! and, optionally, its qualifier as `@qualifier`.
//!
//! A qualifier is what the reference is reached through, as written: a path (`util` in
//! `util::helper()`, `parser::Parser` in `parser::Parser::new()`), an imported module (`os.path`
//! in `os.path.join()`), a receiver (`self`, `this`, `p` in `p.parse()`) or a type
//! (`Parser.create()`). The resolver looks it up in the file's imports first (see
//! `index::resolve`).
//!
//! Imports are not in the tags query: the [`Language::imports`] hook reads them from the syntax
//! tree, and [`Language::module_files`] says which files an import's module is.

pub mod common;
pub mod go;
pub mod modules;
pub mod python;
pub mod rust;
pub mod ts;

use std::path::Path;

use crate::model::Import;
pub use modules::FileSet;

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

    /// The type definition node `def` is declared on when it is not nested inside it, which
    /// goes before its name in its qualified name: `Parser` for Go's
    /// `func (p *Parser) Parse()`, so it is `Parser.Parse`, a method. Default: none.
    fn receiver(&self, _def: tree_sitter::Node<'_>, _src: &[u8]) -> Option<String> {
        None
    }

    /// Every import in the file whose syntax tree is `root` (see [`Import`] for what each field
    /// holds), in source order. Default: none.
    fn imports(&self, _root: tree_sitter::Node<'_>, _src: &[u8]) -> Vec<Import> {
        Vec::new()
    }

    /// The files, among `files`, that module `module` names when file `from` writes it: an
    /// [`Import::module`], or a qualifier's leading segments (`util` of `util::helper()`), joined
    /// with [`Language::scope_separator`]. `from` and the results are repository-relative and
    /// `/`-separated. Empty when it names nothing in the index (a standard-library or
    /// third-party module). Default: none.
    fn module_files(&self, _from: &str, _module: &str, _files: &FileSet) -> Vec<String> {
        Vec::new()
    }

    /// Whether the files in one directory share one scope, so they call each other's
    /// definitions without importing them (a Go package). Default: no.
    fn directory_is_module(&self) -> bool {
        false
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
