//! Python.
//!
//! STUB: registered with its grammar, but its tags query is empty, so Python files are listed
//! without symbols until a later change writes the query.

use crate::lang::Language;

pub struct Python;

/// This file's languages, for the registry.
pub fn languages() -> Vec<Box<dyn Language>> {
    vec![Box::new(Python)]
}

impl Language for Python {
    fn id(&self) -> &'static str {
        "python"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["py", "pyi"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_python::LANGUAGE.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/python.scm")
    }

    fn scope_separator(&self) -> &'static str {
        "."
    }
}
