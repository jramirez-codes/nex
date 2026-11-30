//! Raw references → edges. A reference names a symbol (and maybe its qualifier); the resolver
//! picks the nodes it most likely means, looking first through its file's imports, and says how
//! sure it is with the edge's confidence.
//!
//! For each reference, the first of these that finds anything decides:
//!
//! 1. **Through an import** ([`CONFIDENCE_IMPORT`]). The qualifier's leading segments (or, for a
//!    bare name, the name) are a name the file imports: the target is looked up in the files the
//!    import's module is (the language's `module_files` hook). An import of a module outside the
//!    index (`os`, `fmt`, `react`, `std::io`) resolves to nothing, and the reference then makes
//!    no edge at all: it never falls back to a same-named symbol elsewhere.
//! 2. **Through a path** ([`CONFIDENCE_IMPORT`]), for languages whose qualifiers are paths (`::`):
//!    the qualifier names a module file itself (`util::helper()`, `crate::a::f()`).
//! 3. **A qualified name** ([`CONFIDENCE_QUALIFIED`]): `Parser::new`, `Parser.create`.
//! 4. **A module named by the qualifier** ([`CONFIDENCE_MODULE`]): the qualifier's last segment
//!    is a file's module name. Any other qualifier on a `::` path names something outside the
//!    index (`String::new`) and makes no edge; on a `.` language it is a value
//!    (`p.parse()`), and only methods are looked for, by name, as below.
//! 5. **By name**: in the same file ([`CONFIDENCE_SAME_FILE`]); through a glob import
//!    ([`CONFIDENCE_GLOB_IMPORT`]); in the same module, for a language whose directory is one
//!    (a Go package, [`CONFIDENCE_SAME_MODULE`]); the only one in the whole index
//!    ([`CONFIDENCE_UNIQUE`]).
//!
//! A name that is still ambiguous (several candidates, across files or modules) is recorded at
//! low confidence, not skipped: one edge to each of the first [`MAX_CANDIDATES`] by id, sharing
//! [`CONFIDENCE_AMBIGUOUS`] between them, so each is below every resolved edge and readers can
//! filter them out by confidence.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::lang::{FileSet, Language, Languages};
use crate::model::{Edge, EdgeKind, Import, NodeKey, NodeKind, RawRef};

/// Found through one of the file's imports, or a path naming the module file.
pub const CONFIDENCE_IMPORT: f32 = 1.0;
/// The qualifier and name match a node's qualified name exactly (`Parser::new`), nothing
/// imported.
pub const CONFIDENCE_QUALIFIED: f32 = 0.95;
/// One node of that name in the same file.
pub const CONFIDENCE_SAME_FILE: f32 = 0.9;
/// One node of that name in a module the file glob-imports (`use util::*`, `from m import *`).
pub const CONFIDENCE_GLOB_IMPORT: f32 = 0.85;
/// One node of that name in the same module: another file of the same directory, for a language
/// whose directory is a module (Go).
pub const CONFIDENCE_SAME_MODULE: f32 = 0.8;
/// The qualifier names the module (file) a node of that name is in: `util::helper()` and
/// `src/util.rs`'s `helper`, nothing imported. Also a name found in an imported module's files
/// under another qualified name than the import says.
pub const CONFIDENCE_MODULE: f32 = 0.75;
/// One node of that name in the whole index: the name-only fallback.
pub const CONFIDENCE_UNIQUE: f32 = 0.6;
/// Several candidates: each gets this divided by their number.
pub const CONFIDENCE_AMBIGUOUS: f32 = 0.4;
/// At most this many candidates get an edge from one ambiguous reference.
pub const MAX_CANDIDATES: usize = 5;

/// Qualifiers that say nothing more than the bare name does.
const SELF_QUALIFIERS: [&str; 6] = ["Self", "self", "this", "cls", "crate", "super"];

/// Resolve `refs` (with the imports among them) against every node in the index. `langs` says
/// each file's language, for its imports' modules and its scope separator.
pub fn resolve(nodes: &[NodeKey], refs: &[RawRef], langs: &Languages) -> Vec<Edge> {
    let resolver = Resolver::new(nodes, refs, langs);
    // One edge per (from, to, kind), in that order, with its highest confidence.
    let mut edges: BTreeMap<(&str, &str, &str), (EdgeKind, f32)> = BTreeMap::new();
    for r in refs.iter().filter(|r| r.kind != EdgeKind::Imports) {
        for (target, confidence) in resolver.targets(r) {
            if target.id == r.from {
                continue;
            }
            let edge = edges.entry((&r.from, &target.id, r.kind.as_str())).or_insert((r.kind, confidence));
            edge.1 = edge.1.max(confidence);
        }
    }
    edges.into_iter().map(|((from, to, _), (kind, confidence))| Edge { kind, from: from.to_string(), to: to.to_string(), confidence }).collect()
}

type Index<'a> = HashMap<&'a str, Vec<&'a NodeKey>>;

/// Whether a `reference` edge may point at a node of kind `target`.
fn allowed(reference: EdgeKind, target: NodeKind) -> bool {
    use NodeKind::*;
    match reference {
        // A struct, enum or class is "called" to construct it.
        EdgeKind::Calls => matches!(target, Function | Method | Macro | Struct | Enum | Class),
        EdgeKind::Implements => matches!(target, Trait | Interface | Class),
        EdgeKind::References => {
            matches!(target, Struct | Enum | Union | Trait | Interface | Class | TypeAlias | Constant | Static | Variable)
        }
        EdgeKind::Imports => false,
    }
}

/// Everything resolution looks things up in, built once per run.
struct Resolver<'a> {
    langs: &'a Languages,
    files: FileSet,
    by_name: Index<'a>,
    by_qual_name: Index<'a>,
    imports: HashMap<&'a str, Vec<Import>>,
    /// `(from, module)` → the module's files.
    modules: RefCell<HashMap<(String, String), Vec<String>>>,
}

impl<'a> Resolver<'a> {
    fn new(nodes: &'a [NodeKey], refs: &'a [RawRef], langs: &'a Languages) -> Self {
        let mut by_name: Index<'a> = HashMap::new();
        let mut by_qual_name: Index<'a> = HashMap::new();
        for node in nodes {
            // Nothing ever targets an impl block or a module.
            if !matches!(node.kind, NodeKind::Impl | NodeKind::Module) {
                by_name.entry(&node.name).or_default().push(node);
                by_qual_name.entry(&node.qual_name).or_default().push(node);
            }
        }
        let mut imports: HashMap<&'a str, Vec<Import>> = HashMap::new();
        for r in refs {
            if let Some(import) = Import::from_raw_ref(r) {
                imports.entry(&r.file).or_default().push(import);
            }
        }
        let files = FileSet::new(nodes.iter().map(|n| n.file.as_str()).chain(refs.iter().map(|r| r.file.as_str())));
        Resolver { langs, files, by_name, by_qual_name, imports, modules: RefCell::new(HashMap::new()) }
    }

    fn lang(&self, file: &str) -> Option<&'a dyn Language> {
        self.langs.for_path(Path::new(file))
    }

    /// The files module `module` is, written in `from` (cached).
    fn module_files(&self, lang: &dyn Language, from: &str, module: &str) -> Vec<String> {
        let key = (from.to_string(), module.to_string());
        if let Some(files) = self.modules.borrow().get(&key) {
            return files.clone();
        }
        let files = lang.module_files(from, module, &self.files);
        self.modules.borrow_mut().insert(key, files.clone());
        files
    }

    /// The nodes `r` may target whose qualified name is `qual_name`, in `files`.
    fn qualified_in(&self, r: &RawRef, qual_name: &str, files: &[String]) -> Vec<&'a NodeKey> {
        self.lookup(&self.by_qual_name, r, qual_name).into_iter().filter(|n| files.contains(&n.file)).collect()
    }

    /// The nodes called `key` in `index` that `r` may target.
    fn lookup(&self, index: &Index<'a>, r: &RawRef, key: &str) -> Vec<&'a NodeKey> {
        index.get(key).into_iter().flatten().copied().filter(|n| allowed(r.kind, n.kind)).collect()
    }

    /// The nodes `r` most likely means, each with its confidence.
    fn targets(&self, r: &RawRef) -> Vec<(&'a NodeKey, f32)> {
        let lang = self.lang(&r.file);
        let sep = lang.map_or("::", |l| l.scope_separator());
        let no_imports = Vec::new();
        let imports = self.imports.get(r.file.as_str()).unwrap_or(&no_imports);

        let Some(qualifier) = &r.qualifier else {
            return self.by_name(r, lang, imports, false);
        };
        let segments = split_path(qualifier);
        if let Some(lang) = lang {
            // 1. Through an import.
            if let Some((import, matched)) = longest_import(imports, &segments) {
                return self.through_import(r, lang, import, Some(&segments[matched..]));
            }
            // 2. Through a path naming a module file.
            if sep == "::" {
                for k in (1..=segments.len()).rev() {
                    let files = self.module_files(lang, &r.file, &segments[..k].join(sep));
                    if files.is_empty() {
                        continue;
                    }
                    let qual_name = qualified(&segments[k..], &r.name, sep);
                    let found = self.qualified_in(r, &qual_name, &files);
                    if !found.is_empty() {
                        return spread(found, CONFIDENCE_IMPORT);
                    }
                    break;
                }
            }
        }

        // 3. A qualified name, anywhere.
        let last = segments.last().copied().unwrap_or_default();
        let mut candidates = self.lookup(&self.by_qual_name, r, &format!("{last}::{}", r.name));
        candidates.extend(self.lookup(&self.by_qual_name, r, &format!("{last}.{}", r.name)));
        match candidates.as_slice() {
            [] => {}
            [only] => return vec![(only, CONFIDENCE_QUALIFIED)],
            _ => {
                return match in_file(&candidates, &r.file).as_slice() {
                    [only] => vec![(only, CONFIDENCE_QUALIFIED)],
                    _ => ambiguous(candidates),
                };
            }
        }
        if segments.len() == 1 && SELF_QUALIFIERS.contains(&last) {
            return self.by_name(r, lang, imports, false);
        }

        // 4. The qualifier names a module.
        let in_module: Vec<_> = self.lookup(&self.by_name, r, &r.name).into_iter().filter(|n| module_of(&n.file) == Some(last)).collect();
        match in_module.as_slice() {
            [] => {}
            [only] => return vec![(only, CONFIDENCE_MODULE)],
            _ => return ambiguous(in_module),
        }
        // `String::new` never resolves to some unrelated `new`; `p.parse()` may be any `parse`
        // method.
        if sep == "::" { Vec::new() } else { self.by_name(r, lang, imports, true) }
    }

    /// Step 1: `r`, reached through `import` and then the qualifier segments `rest`. With
    /// `rest` `None`, `r` is a bare name and the import's local name is `r`'s own: it means the
    /// imported symbol itself.
    fn through_import(&self, r: &RawRef, lang: &dyn Language, import: &Import, rest: Option<&[&str]>) -> Vec<(&'a NodeKey, f32)> {
        let sep = lang.scope_separator();
        let files = self.module_files(lang, &r.file, &import.module);
        // The path inside the module, and the name at its end.
        let (path, name): (Vec<&str>, &str) = match (rest, &import.symbol) {
            (Some(rest), Some(symbol)) => (std::iter::once(symbol.as_str()).chain(rest.iter().copied()).collect(), &r.name),
            (Some(rest), None) => (rest.to_vec(), &r.name),
            (None, Some(symbol)) => (Vec::new(), symbol),
            // A module called like a function.
            (None, None) => return Vec::new(),
        };
        let found = self.qualified_in(r, &qualified(&path, name, sep), &files);
        if !found.is_empty() {
            return spread(found, CONFIDENCE_IMPORT);
        }
        // The imported symbol is itself a module: `use crate::util;`, `from pkg import util`.
        if let (Some(symbol), Some(rest)) = (&import.symbol, rest) {
            let sub = self.module_files(lang, &r.file, &join_module(&import.module, symbol, sep));
            let found = self.qualified_in(r, &qualified(rest, &r.name, sep), &sub);
            if !found.is_empty() {
                return spread(found, CONFIDENCE_IMPORT);
            }
        }
        // The name somewhere else in the module's files (a nested definition).
        let named: Vec<_> = self.lookup(&self.by_name, r, name).into_iter().filter(|n| files.contains(&n.file)).collect();
        match named.as_slice() {
            [only] => vec![(only, CONFIDENCE_MODULE)],
            _ => Vec::new(),
        }
    }

    /// Step 5: by name alone. `methods_only` for a call on a value (`p.parse()`), which also
    /// skips the imports: they bind the names of modules and symbols, not of methods.
    fn by_name(&self, r: &RawRef, lang: Option<&dyn Language>, imports: &[Import], methods_only: bool) -> Vec<(&'a NodeKey, f32)> {
        let candidates: Vec<_> = self.lookup(&self.by_name, r, &r.name).into_iter().filter(|n| !methods_only || n.kind == NodeKind::Method).collect();
        let local = in_file(&candidates, &r.file);
        match local.as_slice() {
            [] => {}
            [only] => return vec![(only, CONFIDENCE_SAME_FILE)],
            _ => return ambiguous(local),
        }
        if let (Some(lang), false) = (lang, methods_only) {
            if let Some(import) = imports.iter().find(|i| !i.is_glob() && i.local == r.name) {
                return self.through_import(r, lang, import, None);
            }
            let mut globbed = Vec::new();
            for import in imports.iter().filter(|i| i.is_glob()) {
                let files = self.module_files(lang, &r.file, &import.module);
                globbed.extend(self.qualified_in(r, &r.name, &files));
            }
            match globbed.as_slice() {
                [] => {}
                [only] => return vec![(only, CONFIDENCE_GLOB_IMPORT)],
                _ => return ambiguous(globbed),
            }
        }
        if lang.is_some_and(|l| l.directory_is_module()) {
            let dir = crate::lang::modules::parent(&r.file);
            let same_lang = |file: &str| self.lang(file).map(|l| l.id()) == lang.map(|l| l.id());
            let module: Vec<_> = candidates.iter().copied().filter(|n| crate::lang::modules::parent(&n.file) == dir && same_lang(&n.file)).collect();
            match module.as_slice() {
                [] => {}
                [only] => return vec![(only, CONFIDENCE_SAME_MODULE)],
                _ => return ambiguous(module),
            }
        }
        match candidates.as_slice() {
            [] => Vec::new(),
            [only] => vec![(only, CONFIDENCE_UNIQUE)],
            _ => ambiguous(candidates),
        }
    }
}

/// A qualifier's segments: `a::b` and `a.b` are both `[a, b]`.
fn split_path(qualifier: &str) -> Vec<&str> {
    qualifier.split("::").flat_map(|s| s.split('.')).filter(|s| !s.is_empty()).collect()
}

/// `path` and `name` joined with `sep`.
fn qualified(path: &[&str], name: &str, sep: &str) -> String {
    let mut parts = path.to_vec();
    parts.push(name);
    parts.join(sep)
}

/// Module `module`'s child `name`: `crate::util`, `pkg.util`, and `.util` for Python's `.`.
fn join_module(module: &str, name: &str, sep: &str) -> String {
    if module.is_empty() || module.ends_with(sep.chars().last().unwrap_or('.')) { format!("{module}{name}") } else { format!("{module}{sep}{name}") }
}

/// The non-glob import whose local name is the longest prefix of `segments`, and how many
/// segments it covers.
fn longest_import<'i>(imports: &'i [Import], segments: &[&str]) -> Option<(&'i Import, usize)> {
    imports
        .iter()
        .filter(|i| !i.is_glob())
        .filter_map(|i| {
            let local = split_path(&i.local);
            (!local.is_empty() && segments.starts_with(&local)).then_some((i, local.len()))
        })
        .max_by_key(|&(_, n)| n)
}

fn in_file<'a>(candidates: &[&'a NodeKey], file: &str) -> Vec<&'a NodeKey> {
    candidates.iter().copied().filter(|n| n.file == file).collect()
}

/// The module a file is: its stem, or its directory's name for `mod.rs`, `__init__.py`,
/// `index.ts` and the like.
fn module_of(file: &str) -> Option<&str> {
    let mut parts = file.rsplit('/');
    let name = parts.next()?;
    let stem = name.split('.').next()?;
    if matches!(stem, "mod" | "__init__" | "index") { parts.next() } else { Some(stem) }
}

/// One candidate gets `confidence`; several (overloads, a re-declaration) are ambiguous.
fn spread(candidates: Vec<&NodeKey>, confidence: f32) -> Vec<(&NodeKey, f32)> {
    match candidates.as_slice() {
        [only] => vec![(only, confidence)],
        _ => ambiguous(candidates),
    }
}

/// The first [`MAX_CANDIDATES`] of `candidates` by id, sharing [`CONFIDENCE_AMBIGUOUS`].
fn ambiguous(mut candidates: Vec<&NodeKey>) -> Vec<(&NodeKey, f32)> {
    candidates.sort_by(|a, b| a.id.cmp(&b.id));
    candidates.dedup_by(|a, b| a.id == b.id);
    candidates.truncate(MAX_CANDIDATES);
    let confidence = CONFIDENCE_AMBIGUOUS / candidates.len() as f32;
    candidates.into_iter().map(|n| (n, confidence)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::node_id;

    fn key(file: &str, qual_name: &str, kind: NodeKind) -> NodeKey {
        let name = qual_name.rsplit([':', '.']).next().unwrap().to_string();
        NodeKey { id: node_id(file, qual_name, 0), kind, name, qual_name: qual_name.to_string(), file: file.to_string() }
    }

    fn reference(kind: EdgeKind, name: &str, qualifier: Option<&str>) -> RawRef {
        RawRef { kind, from: "a.rs::main".into(), name: name.into(), qualifier: qualifier.map(String::from), file: "a.rs".into(), line: 1 }
    }

    fn call(name: &str, qualifier: Option<&str>) -> RawRef {
        reference(EdgeKind::Calls, name, qualifier)
    }

    fn found(nodes: &[NodeKey], r: RawRef) -> Vec<(String, f32)> {
        resolve(nodes, &[r], &Languages::all()).into_iter().map(|e| (e.to, e.confidence)).collect()
    }

    /// The edges `refs` (with their files' imports) make, as (from, to, confidence).
    fn edges(nodes: &[NodeKey], refs: &[RawRef]) -> Vec<(String, String, f32)> {
        resolve(nodes, refs, &Languages::all()).into_iter().map(|e| (e.from, e.to, e.confidence)).collect()
    }

    fn call_in(file: &str, from: &str, name: &str, qualifier: Option<&str>) -> RawRef {
        RawRef {
            kind: EdgeKind::Calls,
            from: format!("{file}::{from}"),
            name: name.into(),
            qualifier: qualifier.map(String::from),
            file: file.into(),
            line: 2,
        }
    }

    fn import(file: &str, local: &str, module: &str, symbol: Option<&str>) -> RawRef {
        Import { local: local.into(), module: module.into(), symbol: symbol.map(String::from), line: 1 }.to_raw_ref(file)
    }

    #[test]
    fn a_qualified_match_is_certain() {
        let nodes = [key("b.rs", "Parser::new", NodeKind::Method), key("a.rs", "Config::new", NodeKind::Method)];
        assert_eq!(found(&nodes, call("new", Some("parser::Parser"))), [("b.rs::Parser::new".into(), CONFIDENCE_QUALIFIED)]);
        let dotted = [key("b.py", "Parser.new", NodeKind::Method)];
        assert_eq!(found(&dotted, call("new", Some("m.Parser"))), [("b.py::Parser.new".into(), CONFIDENCE_QUALIFIED)]);
    }

    #[test]
    fn several_qualified_matches_prefer_the_refs_file() {
        let nodes = [key("a.rs", "P::new", NodeKind::Method), key("b.rs", "P::new", NodeKind::Method)];
        assert_eq!(found(&nodes, call("new", Some("P"))), [("a.rs::P::new".into(), CONFIDENCE_QUALIFIED)]);
        let elsewhere = [key("c.rs", "P::new", NodeKind::Method), key("b.rs", "P::new", NodeKind::Method)];
        let half = CONFIDENCE_AMBIGUOUS / 2.0;
        assert_eq!(found(&elsewhere, call("new", Some("P"))), [("b.rs::P::new".into(), half), ("c.rs::P::new".into(), half)]);
    }

    #[test]
    fn same_file_beats_other_files_and_unique_elsewhere_is_found() {
        let nodes = [key("a.rs", "helper", NodeKind::Function), key("b.rs", "helper", NodeKind::Function)];
        assert_eq!(found(&nodes, call("helper", None)), [("a.rs::helper".into(), CONFIDENCE_SAME_FILE)]);
        assert_eq!(found(&nodes[1..], call("helper", None)), [("b.rs::helper".into(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn ambiguous_matches_share_the_confidence_and_are_capped() {
        let nodes: Vec<_> = (0..7).rev().map(|i| key(&format!("f{i}.rs"), "go", NodeKind::Function)).collect();
        let three = resolve(&nodes[4..], &[call("go", None)], &Languages::all());
        assert_eq!(three.len(), 3);
        assert!(three.iter().all(|e| e.confidence == CONFIDENCE_AMBIGUOUS / 3.0));
        let seven = found(&nodes, call("go", None));
        assert_eq!(seven.len(), MAX_CANDIDATES);
        assert_eq!(seven[0].0, "f0.rs::go");
        assert_eq!(seven[4].0, "f4.rs::go");
        assert!(seven.iter().all(|(_, c)| *c == CONFIDENCE_AMBIGUOUS / MAX_CANDIDATES as f32));
    }

    #[test]
    fn unresolved_and_self_references_make_no_edge() {
        let nodes = [key("a.rs", "main", NodeKind::Function)];
        assert!(found(&nodes, call("nothing", None)).is_empty());
        assert!(found(&nodes, call("main", None)).is_empty());
    }

    #[test]
    fn target_kinds_depend_on_the_reference_kind() {
        let nodes = [key("a.rs", "X", NodeKind::Struct), key("b.rs", "X", NodeKind::Trait)];
        assert_eq!(found(&nodes, reference(EdgeKind::Implements, "X", None)), [("b.rs::X".into(), CONFIDENCE_UNIQUE)]);
        assert!(found(&nodes[..1], reference(EdgeKind::Implements, "X", None)).is_empty());
        let never = [key("a.rs", "X", NodeKind::Impl), key("a.rs", "m", NodeKind::Module)];
        assert!(found(&never, call("X", None)).is_empty());
        assert!(found(&never, reference(EdgeKind::References, "m", None)).is_empty());
    }

    #[test]
    fn duplicate_edges_keep_the_highest_confidence_and_are_sorted() {
        let nodes = [key("b.rs", "P::new", NodeKind::Method), key("b.rs", "a", NodeKind::Function)];
        let edges = resolve(&nodes, &[call("new", None), call("new", Some("P")), call("new", None), call("a", None)], &Languages::all());
        let got: Vec<_> = edges.iter().map(|e| (e.to.as_str(), e.confidence)).collect();
        assert_eq!(got, [("b.rs::P::new", CONFIDENCE_QUALIFIED), ("b.rs::a", CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn an_unmatched_qualifier_never_falls_back_to_any_same_named_symbol() {
        // `String::new()` inside a.rs must not become a call to a.rs's own `Config::new`.
        let nodes = [key("a.rs", "Config::new", NodeKind::Method), key("b.rs", "new", NodeKind::Function)];
        assert!(found(&nodes, call("new", Some("String"))).is_empty());
        assert!(found(&nodes, call("new", Some("std::string::String"))).is_empty());
    }

    #[test]
    fn a_qualifier_naming_the_module_resolves_into_that_file() {
        let nodes = [
            key("src/util.rs", "helper", NodeKind::Function),
            key("src/other.rs", "helper", NodeKind::Function),
            key("src/net/mod.rs", "connect", NodeKind::Function),
        ];
        assert_eq!(found(&nodes, call("helper", Some("util"))), [("src/util.rs::helper".to_string(), CONFIDENCE_MODULE)]);
        assert_eq!(found(&nodes, call("helper", Some("crate::util"))), [("src/util.rs::helper".to_string(), CONFIDENCE_MODULE)]);
        assert_eq!(found(&nodes, call("connect", Some("net"))), [("src/net/mod.rs::connect".to_string(), CONFIDENCE_MODULE)]);
        assert!(found(&nodes, call("helper", Some("nope"))).is_empty());
    }

    #[test]
    fn self_crate_and_super_qualifiers_resolve_like_a_bare_name() {
        let nodes = [key("a.rs", "Config::new", NodeKind::Method), key("b.rs", "helper", NodeKind::Function)];
        assert_eq!(found(&nodes, call("new", Some("Self"))), [("a.rs::Config::new".to_string(), CONFIDENCE_SAME_FILE)]);
        assert_eq!(found(&nodes, call("helper", Some("crate"))), [("b.rs::helper".to_string(), CONFIDENCE_UNIQUE)]);
        assert_eq!(found(&nodes, call("helper", Some("super"))), [("b.rs::helper".to_string(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn a_use_resolves_into_the_imported_module_only() {
        let nodes = [
            key("src/lib.rs", "run", NodeKind::Function),
            key("src/util.rs", "helper", NodeKind::Function),
            key("src/other.rs", "helper", NodeKind::Function),
            key("src/parser.rs", "Parser::new", NodeKind::Method),
            key("src/a.rs", "main", NodeKind::Function),
        ];
        let refs = [
            import("src/a.rs", "helper", "crate::util", Some("helper")),
            import("src/a.rs", "P", "crate::parser", Some("Parser")),
            import("src/a.rs", "io", "std", Some("io")),
            call_in("src/a.rs", "main", "helper", None),
            call_in("src/a.rs", "main", "new", Some("P")),
            // Through an import of a module outside the index: no edge, not `src/other.rs`'s.
            call_in("src/a.rs", "main", "helper", Some("io")),
        ];
        assert_eq!(
            edges(&nodes, &refs),
            [
                ("src/a.rs::main".to_string(), "src/parser.rs::Parser::new".to_string(), CONFIDENCE_IMPORT),
                ("src/a.rs::main".to_string(), "src/util.rs::helper".to_string(), CONFIDENCE_IMPORT),
            ]
        );
    }

    #[test]
    fn an_imported_module_and_a_glob_import() {
        let nodes = [
            key("src/util.rs", "helper", NodeKind::Function),
            key("src/other.rs", "helper", NodeKind::Function),
            key("src/net/mod.rs", "connect", NodeKind::Function),
            key("src/lib.rs", "x", NodeKind::Function),
            key("src/a.rs", "main", NodeKind::Function),
        ];
        let refs = [
            import("src/a.rs", "util", "crate", Some("util")),
            import("src/a.rs", "*", "crate::net", None),
            call_in("src/a.rs", "main", "helper", Some("util")),
            call_in("src/a.rs", "main", "connect", None),
        ];
        assert_eq!(
            edges(&nodes, &refs),
            [
                ("src/a.rs::main".to_string(), "src/net/mod.rs::connect".to_string(), CONFIDENCE_GLOB_IMPORT),
                ("src/a.rs::main".to_string(), "src/util.rs::helper".to_string(), CONFIDENCE_IMPORT),
            ]
        );
    }

    #[test]
    fn a_path_qualifier_naming_a_module_file_is_exact() {
        let nodes = [
            key("src/lib.rs", "run", NodeKind::Function),
            key("src/parser.rs", "Parser::new", NodeKind::Method),
            key("src/x.rs", "Parser::new", NodeKind::Method),
        ];
        let refs = [call_in("src/lib.rs", "run", "new", Some("parser::Parser"))];
        assert_eq!(edges(&nodes, &refs), [("src/lib.rs::run".to_string(), "src/parser.rs::Parser::new".to_string(), CONFIDENCE_IMPORT)]);
    }

    #[test]
    fn a_call_on_a_value_looks_for_methods_only() {
        let nodes =
            [key("a.py", "parse", NodeKind::Function), key("b.py", "Parser.parse", NodeKind::Method), key("a.py", "main", NodeKind::Function)];
        let refs = [call_in("a.py", "main", "parse", Some("p"))];
        assert_eq!(edges(&nodes, &refs), [("a.py::main".to_string(), "b.py::Parser.parse".to_string(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn a_directory_module_resolves_bare_names_across_its_files() {
        let nodes = [
            key("pkg/a.go", "Main", NodeKind::Function),
            key("pkg/b.go", "helper", NodeKind::Function),
            key("other/c.go", "helper", NodeKind::Function),
        ];
        let refs = [call_in("pkg/a.go", "Main", "helper", None)];
        assert_eq!(edges(&nodes, &refs), [("pkg/a.go::Main".to_string(), "pkg/b.go::helper".to_string(), CONFIDENCE_SAME_MODULE)]);
    }
}
