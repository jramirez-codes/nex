//! The index's data: [`Node`] (a symbol), [`Edge`] (a resolved reference between two),
//! [`RawRef`] (a reference before resolution), [`Import`] (a name a file imports, kept as a
//! raw reference), [`FileRecord`] and [`FileIndex`] (what extracting one file yields).

use serde::{Deserialize, Serialize};

/// A node's id: `"<file>::<qual_name>"`, with `#2`, `#3`, … appended to later duplicates in
/// the same file (see [`node_id`]). Stable across reindexing while the symbol keeps its name.
pub type NodeId = String;

/// The id of the `n`th (0-based) symbol called `qual_name` in `file`.
pub fn node_id(file: &str, qual_name: &str, n: usize) -> NodeId {
    if n == 0 { format!("{file}::{qual_name}") } else { format!("{file}::{qual_name}#{}", n + 1) }
}

/// What kind of symbol a node is. The tags query's `@definition.<kind>` capture names it
/// (see [`NodeKind::from_capture`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Module,
    Struct,
    Enum,
    Union,
    Trait,
    Interface,
    Class,
    Impl,
    Function,
    Method,
    Constant,
    Static,
    TypeAlias,
    Macro,
    Field,
    Variable,
}

impl NodeKind {
    pub const ALL: [NodeKind; 16] = [
        NodeKind::Module,
        NodeKind::Struct,
        NodeKind::Enum,
        NodeKind::Union,
        NodeKind::Trait,
        NodeKind::Interface,
        NodeKind::Class,
        NodeKind::Impl,
        NodeKind::Function,
        NodeKind::Method,
        NodeKind::Constant,
        NodeKind::Static,
        NodeKind::TypeAlias,
        NodeKind::Macro,
        NodeKind::Field,
        NodeKind::Variable,
    ];

    /// The name stored in the index and shown to agents: `"function"`, `"type_alias"`, ….
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Module => "module",
            NodeKind::Struct => "struct",
            NodeKind::Enum => "enum",
            NodeKind::Union => "union",
            NodeKind::Trait => "trait",
            NodeKind::Interface => "interface",
            NodeKind::Class => "class",
            NodeKind::Impl => "impl",
            NodeKind::Function => "function",
            NodeKind::Method => "method",
            NodeKind::Constant => "constant",
            NodeKind::Static => "static",
            NodeKind::TypeAlias => "type_alias",
            NodeKind::Macro => "macro",
            NodeKind::Field => "field",
            NodeKind::Variable => "variable",
        }
    }

    /// The inverse of [`NodeKind::as_str`].
    pub fn parse(s: &str) -> Option<NodeKind> {
        NodeKind::ALL.into_iter().find(|k| k.as_str() == s)
    }

    /// The kind a tags-query capture names: `"definition.function"` → `Function`. Takes the
    /// part after `definition.`; `None` for any other capture.
    pub fn from_capture(capture: &str) -> Option<NodeKind> {
        NodeKind::parse(capture.strip_prefix("definition.")?)
    }

    /// Kinds that hold other definitions (a function inside one, other than a module, is a
    /// method).
    pub fn is_container(self) -> bool {
        matches!(
            self,
            NodeKind::Module
                | NodeKind::Struct
                | NodeKind::Enum
                | NodeKind::Union
                | NodeKind::Trait
                | NodeKind::Interface
                | NodeKind::Class
                | NodeKind::Impl
        )
    }

    /// Kinds that declare a type.
    pub fn is_type(self) -> bool {
        matches!(
            self,
            NodeKind::Struct | NodeKind::Enum | NodeKind::Union | NodeKind::Trait | NodeKind::Interface | NodeKind::Class | NodeKind::TypeAlias
        )
    }
}

/// Where a node sits in its file. Lines are 1-based and inclusive; bytes are a half-open range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Span {
    pub start_line: u32,
    pub end_line: u32,
    pub start_byte: u32,
    pub end_byte: u32,
}

/// A symbol: a function, a type, a method, ….
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
    /// The bare name: `new`.
    pub name: String,
    /// The name inside its file's scopes, joined with the language's separator: `Parser::new`.
    pub qual_name: String,
    /// Repository-relative, `/`-separated on every OS.
    pub file: String,
    pub span: Span,
    /// The declaration without its body: `pub fn new(src: &str) -> Parser`.
    pub signature: String,
    /// The doc comment, with its comment markers stripped.
    pub doc: Option<String>,
}

/// What kind of reference an edge (or raw reference) is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    /// `from` calls `to`. Tags capture `@reference.call`.
    Calls,
    /// `from` names `to` (a type, a constant) without calling it. `@reference.type` and any
    /// other `@reference.*` capture.
    References,
    /// `from` implements trait/interface `to`. `@reference.implementation`.
    Implements,
    /// Only on a raw reference, never an edge: an import (see [`Import`]), which the resolver
    /// uses to resolve the other references in its file.
    Imports,
}

impl EdgeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EdgeKind::Calls => "calls",
            EdgeKind::References => "references",
            EdgeKind::Implements => "implements",
            EdgeKind::Imports => "imports",
        }
    }

    pub fn parse(s: &str) -> Option<EdgeKind> {
        [EdgeKind::Calls, EdgeKind::References, EdgeKind::Implements, EdgeKind::Imports].into_iter().find(|k| k.as_str() == s)
    }

    /// The kind a tags-query capture names: `"reference.call"` → `Calls`,
    /// `"reference.implementation"` → `Implements`, any other `"reference.*"` → `References`.
    pub fn from_capture(capture: &str) -> Option<EdgeKind> {
        match capture.strip_prefix("reference.")? {
            "call" => Some(EdgeKind::Calls),
            "implementation" => Some(EdgeKind::Implements),
            _ => Some(EdgeKind::References),
        }
    }
}

/// A resolved reference from one node to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub kind: EdgeKind,
    pub from: NodeId,
    pub to: NodeId,
    /// How sure the resolver is this is the node meant, in `0.0..=1.0` (see `index::resolve`).
    pub confidence: f32,
}

/// A reference as extracted from one file, before it is resolved against the whole index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawRef {
    pub kind: EdgeKind,
    /// The innermost definition the reference sits in.
    pub from: NodeId,
    /// The name as written, last segment only: `new` for `Parser::new(…)`.
    pub name: String,
    /// The qualifier as written, if any: `Parser` for `Parser::new(…)`, `self.parser` → `None`.
    pub qualifier: Option<String>,
    /// The file the reference is in (repository-relative, `/`-separated).
    pub file: String,
    /// 1-based line of the reference.
    pub line: u32,
}

/// A name a file imports, from a language's [`imports`](crate::lang::Language::imports) hook.
///
/// It is stored as a [`RawRef`] of kind [`EdgeKind::Imports`] (see [`Import::to_raw_ref`]), so
/// the store keeps it like any other reference and the resolver gets it back with the rest.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Import {
    /// The name the import binds in the file: `h` for `use util::helper as h;`, `u` for
    /// `import * as u from "./util"`, `util` for Go's `import "example.com/m/util"`, `os.path`
    /// for Python's `import os.path`. [`Import::GLOB`] for an import of everything a module
    /// exports (`use util::*;`, `from m import *`, Go's `import . "m"`).
    pub local: String,
    /// The module as the import writes it, quotes removed: `crate::util`, `./util`, `..pkg.util`,
    /// `example.com/m/util`. The language's [`module_files`](crate::lang::Language::module_files)
    /// hook turns it into files.
    pub module: String,
    /// The name imported from the module: `helper` for `use util::helper as h;`, `default` for
    /// a JS default import. `None` when the binding is the module itself (`import os`,
    /// `import * as u`, a Go import, `use crate::util;`) or a glob.
    pub symbol: Option<String>,
    /// 1-based line of the import.
    pub line: u32,
}

impl Import {
    /// The [`Import::local`] of a glob import.
    pub const GLOB: &'static str = "*";

    /// The raw reference that stores this import, for file `file`: kind
    /// [`EdgeKind::Imports`], `from` the file's path (an import belongs to no definition),
    /// `name` the local name, `qualifier` the module and the symbol joined by a tab.
    pub fn to_raw_ref(&self, file: &str) -> RawRef {
        let qualifier = match &self.symbol {
            Some(symbol) => format!("{}\t{symbol}", self.module),
            None => self.module.clone(),
        };
        RawRef {
            kind: EdgeKind::Imports,
            from: file.to_string(),
            name: self.local.clone(),
            qualifier: Some(qualifier),
            file: file.to_string(),
            line: self.line,
        }
    }

    /// The import a raw reference stores, if it stores one.
    pub fn from_raw_ref(r: &RawRef) -> Option<Import> {
        if r.kind != EdgeKind::Imports {
            return None;
        }
        let qualifier = r.qualifier.as_deref()?;
        let (module, symbol) = match qualifier.split_once('\t') {
            Some((module, symbol)) => (module, Some(symbol.to_string())),
            None => (qualifier, None),
        };
        Some(Import { local: r.name.clone(), module: module.to_string(), symbol, line: r.line })
    }

    /// Whether this is a glob import.
    pub fn is_glob(&self) -> bool {
        self.local == Import::GLOB
    }
}

/// One indexed file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRecord {
    /// Repository-relative, `/`-separated on every OS.
    pub path: String,
    /// The [`Language::id`](crate::lang::Language::id) it was parsed as.
    pub lang: String,
    /// blake3 of its contents, hex.
    pub hash: String,
    /// What extracted it (see `index::extract::extractor_fingerprint`): a file is extracted
    /// again when this changes, even if its contents didn't.
    pub extractor: String,
    pub bytes: u64,
    pub lines: u32,
    /// Its contents' tokens (cl100k), counted when it was indexed: what reading the whole file
    /// would cost, for the savings ledger.
    pub tokens: u64,
}

/// What extracting one file yields: everything the store keeps for it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileIndex {
    pub file: Option<FileRecord>,
    pub nodes: Vec<Node>,
    pub refs: Vec<RawRef>,
}

/// The fields of a node the resolver needs, for the whole index at once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeKey {
    pub id: NodeId,
    pub kind: NodeKind,
    pub name: String,
    pub qual_name: String,
    pub file: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_round_trip_through_their_names() {
        for k in NodeKind::ALL {
            assert_eq!(NodeKind::parse(k.as_str()), Some(k));
        }
        assert_eq!(NodeKind::from_capture("definition.type_alias"), Some(NodeKind::TypeAlias));
        assert_eq!(NodeKind::from_capture("name"), None);
        assert_eq!(EdgeKind::from_capture("reference.call"), Some(EdgeKind::Calls));
        assert_eq!(EdgeKind::from_capture("reference.type"), Some(EdgeKind::References));
        assert_eq!(EdgeKind::from_capture("definition.function"), None);
    }

    #[test]
    fn imports_round_trip_through_raw_refs() {
        let with_symbol = Import { local: "h".into(), module: "crate::util".into(), symbol: Some("helper".into()), line: 3 };
        let module = Import { local: "u".into(), module: "./util".into(), symbol: None, line: 1 };
        for import in [with_symbol, module] {
            let r = import.to_raw_ref("src/a.rs");
            assert_eq!((r.kind, r.from.as_str(), r.file.as_str()), (EdgeKind::Imports, "src/a.rs", "src/a.rs"));
            assert_eq!(Import::from_raw_ref(&r), Some(import));
        }
        let call = RawRef { kind: EdgeKind::Calls, from: "a".into(), name: "f".into(), qualifier: None, file: "a.rs".into(), line: 1 };
        assert_eq!(Import::from_raw_ref(&call), None);
        assert_eq!(EdgeKind::parse("imports"), Some(EdgeKind::Imports));
    }

    #[test]
    fn duplicate_names_get_numbered_ids() {
        assert_eq!(node_id("src/a.rs", "Foo::new", 0), "src/a.rs::Foo::new");
        assert_eq!(node_id("src/a.rs", "Foo::new", 1), "src/a.rs::Foo::new#2");
    }
}
