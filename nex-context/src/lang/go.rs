//! Go.
//!
//! STUB: registered with its grammar, but its tags query is empty, so Go files are listed
//! without symbols until a later change writes the query.

use crate::lang::Language;

pub struct Go;

/// This file's languages, for the registry.
pub fn languages() -> Vec<Box<dyn Language>> {
    vec![Box::new(Go)]
}

impl Language for Go {
    fn id(&self) -> &'static str {
        "go"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["go"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_go::LANGUAGE.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/go.scm")
    }

    fn scope_separator(&self) -> &'static str {
        "."
    }

    fn directory_is_module(&self) -> bool {
        true
    }
}
