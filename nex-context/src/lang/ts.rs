//! TypeScript, TSX and JavaScript.
//!
//! STUB: registered with their grammars, but their tags queries are empty, so their files are
//! listed without symbols until a later change writes the queries.

use crate::lang::Language;

pub struct TypeScript;
pub struct Tsx;
pub struct JavaScript;

/// This file's languages, for the registry.
pub fn languages() -> Vec<Box<dyn Language>> {
    vec![Box::new(TypeScript), Box::new(Tsx), Box::new(JavaScript)]
}

impl Language for TypeScript {
    fn id(&self) -> &'static str {
        "typescript"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["ts", "mts", "cts"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/typescript.scm")
    }

    fn scope_separator(&self) -> &'static str {
        "."
    }
}

impl Language for Tsx {
    fn id(&self) -> &'static str {
        "tsx"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["tsx"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_typescript::LANGUAGE_TSX.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/typescript.scm")
    }

    fn scope_separator(&self) -> &'static str {
        "."
    }
}

impl Language for JavaScript {
    fn id(&self) -> &'static str {
        "javascript"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["js", "mjs", "cjs", "jsx"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_javascript::LANGUAGE.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/javascript.scm")
    }

    fn scope_separator(&self) -> &'static str {
        "."
    }
}
