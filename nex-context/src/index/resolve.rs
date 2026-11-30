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
//!    no edge at all: it never falls back to a same-named symbol elsewhere. A module in the index
//!    that doesn't define the name (it re-exports it: a TS barrel, a package's `__init__.py`)
//!    passes the reference on to the steps below.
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
//! Every step looks only at nodes in files of the reference's language family (TypeScript, TSX
//! and JavaScript are one; every other language is its own).
//!
//! A name that is still ambiguous (several candidates, across files or modules) is recorded at
//! low confidence, not skipped: one edge to each of the first [`MAX_CANDIDATES`] by id, sharing
//! [`CONFIDENCE_AMBIGUOUS`] between them, so each is below every resolved edge and readers can
//! filter them out by confidence.
//!
//! A run precomputes each file's language and family, the name indexes (keyed by family) and each
//! file's imports, then resolves the references in parallel. [`resolve`] does every one of them;
//! after a change, [`resolve_changed`] does only those the change can affect, keeps the other
//! edges, and gives the same result.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{PoisonError, RwLock};

use rayon::prelude::*;

use crate::lang::{FileSet, Language, Languages, go};
use crate::model::{Edge, EdgeKind, Import, Node, NodeKey, NodeKind, RawRef};

/// Bump when resolution changes (which edges a reference makes, or their confidence): the
/// snapshot records the version its edges were resolved by, and edges from another version
/// are all resolved again, since an incremental resolve would keep the old ones it didn't touch.
pub const RESOLVER_VERSION: u32 = 1;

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

/// What resolution reads of a node, borrowed from a [`NodeKey`] or a [`Node`].
struct Key<'a> {
    id: &'a str,
    kind: NodeKind,
    name: &'a str,
    qual_name: &'a str,
    file: &'a str,
}

/// Resolve `refs` (with the imports among them) against every node in the index. `langs` says
/// each file's language, for its imports' modules and its scope separator.
pub fn resolve(nodes: &[NodeKey], refs: &[RawRef], langs: &Languages) -> Vec<Edge> {
    let keys: Vec<Key> = nodes.iter().map(|n| Key { id: &n.id, kind: n.kind, name: &n.name, qual_name: &n.qual_name, file: &n.file }).collect();
    resolve_all(&keys, refs, langs, &[])
}

/// [`resolve`] for the repository at `root`: Go imports also resolve through its go.mod files.
pub fn resolve_at(root: &Path, nodes: &[NodeKey], refs: &[RawRef], langs: &Languages) -> Vec<Edge> {
    let keys: Vec<Key> = nodes.iter().map(|n| Key { id: &n.id, kind: n.kind, name: &n.name, qual_name: &n.qual_name, file: &n.file }).collect();
    let modules = go_modules(root, keys.iter().map(|k| k.file).chain(refs.iter().map(|r| r.file.as_str())));
    resolve_all(&keys, refs, langs, &modules)
}

/// The Go modules (directory, module path) of the repository at `root` whose files with nodes or
/// references are `files`: what [`resolve_at`] resolves Go imports through. See
/// [`go::read_go_modules`].
pub fn go_modules<'f>(root: &Path, files: impl IntoIterator<Item = &'f str>) -> Vec<(String, String)> {
    go::read_go_modules(root, &FileSet::new(files))
}

/// [`resolve`] over borrowed nodes: every reference but the imports.
fn resolve_all(keys: &[Key], refs: &[RawRef], langs: &Languages, go_modules: &[(String, String)]) -> Vec<Edge> {
    let selected: Vec<&RawRef> = refs.iter().filter(|r| r.kind != EdgeKind::Imports).collect();
    Resolver::new(keys, refs, langs, go_modules).edges(&selected)
}

/// Where an edge goes in the output: by `from`, `to`, then kind name.
fn order(e: &Edge) -> (&str, &str, &str) {
    (&e.from, &e.to, e.kind.as_str())
}

/// What a change to the index touched, for [`resolve_changed`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Resolve every reference again: the edges were stale before the change, the set of files
    /// with nodes or references changed, or the Go modules (go.mod files) did (either moves what
    /// imports' modules resolve to).
    pub full: bool,
    /// The files whose nodes and references were replaced or removed.
    pub files: HashSet<String>,
    /// The names of the nodes in those files, before the change and after it.
    pub names: HashSet<String>,
    /// The Go modules to resolve Go imports through ([`go_modules`]); a change to them since the
    /// edges were resolved sets `full`.
    pub go_modules: Vec<(String, String)>,
}

/// The edges for the index `nodes` and `refs` after a change described by `changes`, given
/// `old`, the edges resolved before it. With `changes.full`, the same as [`resolve`]; otherwise
/// only the references the change can affect are resolved again and the rest of `old` is kept.
/// Either way the result equals what [`resolve`] would give, in the same order.
///
/// Edges are kept or redone a `from` node at a time (its references are all in one file, and
/// their edges are merged by `(from, to, kind)`, so one of them can't be redone alone). A `from`
/// is redone if:
///
/// - one of its references is in a changed file: the reference, or the file's imports, may differ;
/// - one of its references has a changed name: resolution looks nodes up by the reference's name,
///   so what it finds can differ only if a node of that name appeared, went or changed;
/// - its file imports a changed name, as the symbol or as the local name: through an import the
///   name looked up is the imported symbol (`h()` after `use util::helper as h;`), or for a JS
///   default import the local name, not necessarily the reference's;
/// - one of its old edges points at a node that is gone, or in a changed file.
///
/// Everything else resolution depends on is paths: which files there are decides what a module
/// resolves to, and a change to that set sets `changes.full`. An old edge whose `from` has no
/// reference left is dropped.
pub fn resolve_changed(nodes: &[Node], refs: &[RawRef], old: Vec<Edge>, changes: &Changes, langs: &Languages) -> Vec<Edge> {
    let keys: Vec<Key> = nodes.iter().map(|n| Key { id: &n.id, kind: n.kind, name: &n.name, qual_name: &n.qual_name, file: &n.file }).collect();
    if changes.full {
        return resolve_all(&keys, refs, langs, &changes.go_modules);
    }

    // The files that import a changed name.
    let import_hit: HashSet<&str> = refs
        .iter()
        .filter(|r| Import::from_raw_ref(r).is_some_and(|i| changes.names.contains(&i.local) || i.symbol.is_some_and(|s| changes.names.contains(&s))))
        .map(|r| r.file.as_str())
        .collect();
    let references = || refs.iter().filter(|r| r.kind != EdgeKind::Imports);
    let current_froms: HashSet<&str> = references().map(|r| r.from.as_str()).collect();
    let mut dirty: HashSet<&str> = references()
        .filter(|r| changes.files.contains(&r.file) || changes.names.contains(&r.name) || import_hit.contains(r.file.as_str()))
        .map(|r| r.from.as_str())
        .collect();
    let node_files: HashMap<&str, &str> = keys.iter().map(|n| (n.id, n.file)).collect();
    // A `from` that is no longer current has nothing to redo, and its edges are dropped below.
    dirty.extend(
        old.iter()
            .filter(|e| node_files.get(e.to.as_str()).is_none_or(|&file| changes.files.contains(file)))
            .filter_map(|e| current_froms.get(e.from.as_str()).copied()),
    );

    let selected: Vec<&RawRef> = references().filter(|r| dirty.contains(r.from.as_str())).collect();
    let mut edges = if selected.is_empty() { Vec::new() } else { Resolver::new(&keys, refs, langs, &changes.go_modules).edges(&selected) };
    // The kept and the new edges have disjoint `from`s, so they never collide.
    edges.extend(old.into_iter().filter(|e| !dirty.contains(e.from.as_str()) && current_froms.contains(e.from.as_str())));
    edges.sort_by(|a, b| order(a).cmp(&order(b)));
    edges
}

/// A language family: see [`family_of`].
type Family = Option<&'static str>;

/// Nodes by a name (or qualified name) within a language family.
type Index<'a> = HashMap<(Family, &'a str), Vec<&'a Key<'a>>>;

/// Nodes by a name, for a reference from a file of no language, which sees every family.
type AnyFamily<'a> = HashMap<&'a str, Vec<&'a Key<'a>>>;

/// One of the two lookups nodes are found by: by name or by qualified name.
#[derive(Default)]
struct Names<'a> {
    by_family: Index<'a>,
    /// Filled only if some reference is in a file of no language.
    any: AnyFamily<'a>,
}

impl<'a> Names<'a> {
    fn insert(&mut self, family: Family, name: &'a str, node: &'a Key<'a>, any: bool) {
        self.by_family.entry((family, name)).or_default().push(node);
        if any {
            self.any.entry(name).or_default().push(node);
        }
    }

    /// The nodes called `name` that a reference of `family` sees.
    fn get<'s>(&'s self, family: Family, name: &'s str) -> &'s [&'a Key<'a>] {
        let found = match family {
            Some(_) => self.by_family.get(&(family, name)),
            None => self.any.get(name),
        };
        found.map_or(&[], Vec::as_slice)
    }
}

/// Whether a `reference` edge may point at a node of kind `target`.
fn allowed(reference: EdgeKind, target: NodeKind) -> bool {
    use NodeKind::*;
    match reference {
        // A struct, enum or class is "called" to construct it.
        EdgeKind::Calls => matches!(target, Function | Method | Macro | Struct | Enum | Class),
        EdgeKind::Implements => matches!(target, Trait | Interface | Class),
        EdgeKind::References => target.is_type() || matches!(target, Constant | Static | Variable),
        EdgeKind::Imports => false,
    }
}

/// Which languages `lang`'s files can call into without a foreign-function layer: TypeScript, TSX
/// and JavaScript are one family, every other language its own.
fn family_of(lang: &dyn Language) -> &'static str {
    match lang.id() {
        "typescript" | "tsx" | "javascript" => "js",
        id => id,
    }
}

/// An import, with its local name's segments (see [`split_path`]).
struct FileImport {
    import: Import,
    local: Vec<String>,
}

impl From<Import> for FileImport {
    fn from(import: Import) -> Self {
        let local = split_path(&import.local).into_iter().map(String::from).collect();
        FileImport { import, local }
    }
}

/// Everything resolution looks things up in, built once per run.
struct Resolver<'a> {
    langs: &'a Languages,
    files: FileSet,
    /// The language and family of every file with a node or a reference.
    file_langs: HashMap<&'a str, (Option<&'a dyn Language>, Family)>,
    by_name: Names<'a>,
    by_qual_name: Names<'a>,
    imports: HashMap<&'a str, Vec<FileImport>>,
    /// `(from, module)` → the module's files.
    modules: RwLock<HashMap<(String, String), Vec<String>>>,
}

impl<'a> Resolver<'a> {
    fn new(nodes: &'a [Key<'a>], refs: &'a [RawRef], langs: &'a Languages, go_modules: &[(String, String)]) -> Self {
        let mut file_langs: HashMap<&'a str, (Option<&'a dyn Language>, Family)> = HashMap::new();
        for file in nodes.iter().map(|n| n.file).chain(refs.iter().map(|r| r.file.as_str())) {
            file_langs.entry(file).or_insert_with(|| {
                let lang = langs.for_path(Path::new(file));
                (lang, lang.map(family_of))
            });
        }
        let any = refs.iter().any(|r| file_langs[r.file.as_str()].1.is_none());
        let mut by_name = Names::default();
        let mut by_qual_name = Names::default();
        for node in nodes {
            // Nothing ever targets an impl block or a module.
            if !matches!(node.kind, NodeKind::Impl | NodeKind::Module) {
                let family = file_langs[node.file].1;
                by_name.insert(family, node.name, node, any);
                by_qual_name.insert(family, node.qual_name, node, any);
            }
        }
        let mut imports: HashMap<&'a str, Vec<FileImport>> = HashMap::new();
        for r in refs {
            if let Some(import) = Import::from_raw_ref(r) {
                imports.entry(&r.file).or_default().push(import.into());
            }
        }
        let mut files = FileSet::new(nodes.iter().map(|n| n.file).chain(refs.iter().map(|r| r.file.as_str())));
        if !go_modules.is_empty() {
            files = files.with_go_modules(go_modules.to_vec());
        }
        Resolver { langs, files, file_langs, by_name, by_qual_name, imports, modules: RwLock::default() }
    }

    /// The edges `refs` make, resolved in parallel: one per (from, to, kind), in that order, with
    /// its highest confidence.
    fn edges(&self, refs: &[&RawRef]) -> Vec<Edge> {
        let found: Vec<(&str, &str, EdgeKind, f32)> = refs
            .par_iter()
            .flat_map_iter(|&r| {
                self.targets(r)
                    .into_iter()
                    .filter(|(target, _)| target.id != r.from)
                    .map(|(target, confidence)| (r.from.as_str(), target.id, r.kind, confidence))
            })
            .collect();
        let mut edges: BTreeMap<(&str, &str, &str), (EdgeKind, f32)> = BTreeMap::new();
        for (from, to, kind, confidence) in found {
            let edge = edges.entry((from, to, kind.as_str())).or_insert((kind, confidence));
            edge.1 = edge.1.max(confidence);
        }
        edges.into_iter().map(|((from, to, _), (kind, confidence))| Edge { kind, from: from.to_string(), to: to.to_string(), confidence }).collect()
    }

    fn lang(&self, file: &str) -> Option<&'a dyn Language> {
        match self.file_langs.get(file) {
            Some(&(lang, _)) => lang,
            None => self.langs.for_path(Path::new(file)),
        }
    }

    /// The files module `module` is, written in `from` (cached).
    fn module_files(&self, lang: &dyn Language, from: &str, module: &str) -> Vec<String> {
        let key = (from.to_string(), module.to_string());
        if let Some(files) = self.modules.read().unwrap_or_else(PoisonError::into_inner).get(&key) {
            return files.clone();
        }
        let files = lang.module_files(from, module, &self.files);
        self.modules.write().unwrap_or_else(PoisonError::into_inner).insert(key, files.clone());
        files
    }

    /// The nodes `r` may target whose qualified name is `qual_name`, in `files`.
    fn qualified_in(&self, r: &RawRef, qual_name: &str, files: &[String]) -> Vec<&'a Key<'a>> {
        self.lookup(&self.by_qual_name, r, qual_name).into_iter().filter(|n| files.iter().any(|f| f == n.file)).collect()
    }

    /// The nodes called `key` in `index` that `r` may target: of an allowed kind, and in a
    /// file of `r`'s language family (a Python call never means a TypeScript function).
    fn lookup(&self, index: &Names<'a>, r: &RawRef, key: &str) -> Vec<&'a Key<'a>> {
        index.get(self.family(&r.file), key).iter().copied().filter(|n| allowed(r.kind, n.kind)).collect()
    }

    /// `file`'s language family (see [`family_of`]). `None` for no language.
    fn family(&self, file: &str) -> Family {
        match self.file_langs.get(file) {
            Some(&(_, family)) => family,
            None => self.langs.for_path(Path::new(file)).map(family_of),
        }
    }

    /// The nodes `r` most likely means, each with its confidence.
    fn targets(&self, r: &RawRef) -> Vec<(&'a Key<'a>, f32)> {
        let lang = self.lang(&r.file);
        let sep = lang.map_or("::", |l| l.scope_separator());
        let imports = self.imports.get(r.file.as_str()).map_or(&[][..], Vec::as_slice);

        let Some(qualifier) = &r.qualifier else {
            return self.by_name(r, lang, imports, false);
        };
        let segments = split_path(qualifier);
        if let Some(lang) = lang {
            // 1. Through an import.
            if let Some((import, matched)) = longest_import(imports, &segments)
                && let Some(found) = self.through_import(r, lang, import, Some(&segments[matched..]))
            {
                return found;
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
            // `self.parse()` on a `.` language is a method, never an imported function.
            return self.by_name(r, lang, imports, sep == ".");
        }

        // 4. The qualifier names a module.
        let in_module: Vec<_> = self.lookup(&self.by_name, r, &r.name).into_iter().filter(|n| module_of(n.file) == Some(last)).collect();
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
    ///
    /// `None` when the module is in the index but nothing in it matches (a name it re-exports
    /// from another module, `export { x } from './x'` or a package's `__init__.py`): the caller
    /// goes on to the other steps. An empty list (no edge, nothing else tried) when the module
    /// is outside the index.
    fn through_import(&self, r: &RawRef, lang: &dyn Language, import: &Import, rest: Option<&[&str]>) -> Option<Vec<(&'a Key<'a>, f32)>> {
        let sep = lang.scope_separator();
        let files = self.module_files(lang, &r.file, &import.module);
        if files.is_empty() {
            return Some(Vec::new());
        }
        // A JS default import is known by the name it binds: `import helper from './util'`
        // most often means `export default function helper`.
        let symbol = import.symbol.as_deref().map(|s| if s == "default" { import.local.as_str() } else { s });
        // The path inside the module, and the name at its end.
        let (path, name): (Vec<&str>, &str) = match (rest, symbol) {
            (Some(rest), Some(symbol)) => (std::iter::once(symbol).chain(rest.iter().copied()).collect(), &r.name),
            (Some(rest), None) => (rest.to_vec(), &r.name),
            (None, Some(symbol)) => (Vec::new(), symbol),
            // A module called like a function.
            (None, None) => return Some(Vec::new()),
        };
        let found = self.qualified_in(r, &qualified(&path, name, sep), &files);
        if !found.is_empty() {
            return Some(spread(found, CONFIDENCE_IMPORT));
        }
        // The path goes through a submodule: `use crate::util;` or `from pkg import util` and
        // then `util::f()`, or `import pkg` and then `pkg.util.f()`.
        if let Some((sub, rest)) = match (symbol, rest) {
            (Some(symbol), Some(rest)) => Some((symbol, rest)),
            (None, Some([first, rest @ ..])) => Some((*first, rest)),
            _ => None,
        } {
            let sub = self.module_files(lang, &r.file, &join_module(&import.module, sub, sep));
            let found = self.qualified_in(r, &qualified(rest, &r.name, sep), &sub);
            if !found.is_empty() {
                return Some(spread(found, CONFIDENCE_IMPORT));
            }
        }
        // The name somewhere else in the module's files (a nested definition).
        let named: Vec<_> = self.lookup(&self.by_name, r, name).into_iter().filter(|n| files.iter().any(|f| f == n.file)).collect();
        match named.as_slice() {
            [only] => Some(vec![(only, CONFIDENCE_MODULE)]),
            _ => None,
        }
    }

    /// Step 5: by name alone. `methods_only` for a call on a value (`p.parse()`), which also
    /// skips the imports: they bind the names of modules and symbols, not of methods.
    fn by_name(&self, r: &RawRef, lang: Option<&dyn Language>, imports: &[FileImport], methods_only: bool) -> Vec<(&'a Key<'a>, f32)> {
        let candidates: Vec<_> = self.lookup(&self.by_name, r, &r.name).into_iter().filter(|n| !methods_only || n.kind == NodeKind::Method).collect();
        let local = in_file(&candidates, &r.file);
        match local.as_slice() {
            [] => {}
            [only] => return vec![(only, CONFIDENCE_SAME_FILE)],
            _ => return ambiguous(local),
        }
        if let (Some(lang), false) = (lang, methods_only) {
            if let Some(import) = imports.iter().map(|i| &i.import).find(|i| !i.is_glob() && i.local == r.name)
                && let Some(found) = self.through_import(r, lang, import, None)
            {
                return found;
            }
            let mut globbed = Vec::new();
            for import in imports.iter().map(|i| &i.import).filter(|i| i.is_glob()) {
                let files = self.module_files(lang, &r.file, &import.module);
                globbed.extend(self.qualified_in(r, &r.name, &files));
            }
            // The same module may be glob-imported twice (at the top and in a nested module).
            globbed.sort_by(|a, b| a.id.cmp(b.id));
            globbed.dedup_by(|a, b| a.id == b.id);
            match globbed.as_slice() {
                [] => {}
                [only] => return vec![(only, CONFIDENCE_GLOB_IMPORT)],
                _ => return ambiguous(globbed),
            }
        }
        if lang.is_some_and(|l| l.directory_is_module()) {
            let dir = crate::lang::modules::parent(&r.file);
            let same_lang = |file: &str| self.lang(file).map(|l| l.id()) == lang.map(|l| l.id());
            let module: Vec<_> = candidates.iter().copied().filter(|n| crate::lang::modules::parent(n.file) == dir && same_lang(n.file)).collect();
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
fn longest_import<'i>(imports: &'i [FileImport], segments: &[&str]) -> Option<(&'i Import, usize)> {
    imports
        .iter()
        .filter(|i| !i.import.is_glob())
        .filter_map(|i| {
            let n = i.local.len();
            let prefix = n > 0 && segments.len() >= n && segments.iter().zip(&i.local).all(|(s, l)| *s == l.as_str());
            prefix.then_some((&i.import, n))
        })
        .max_by_key(|&(_, n)| n)
}

fn in_file<'a>(candidates: &[&'a Key<'a>], file: &str) -> Vec<&'a Key<'a>> {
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
fn spread<'a>(candidates: Vec<&'a Key<'a>>, confidence: f32) -> Vec<(&'a Key<'a>, f32)> {
    match candidates.as_slice() {
        [only] => vec![(only, confidence)],
        _ => ambiguous(candidates),
    }
}

/// The first [`MAX_CANDIDATES`] of `candidates` by id, sharing [`CONFIDENCE_AMBIGUOUS`].
fn ambiguous<'a>(mut candidates: Vec<&'a Key<'a>>) -> Vec<(&'a Key<'a>, f32)> {
    candidates.sort_by(|a, b| a.id.cmp(b.id));
    candidates.dedup_by(|a, b| a.id == b.id);
    candidates.truncate(MAX_CANDIDATES);
    let confidence = CONFIDENCE_AMBIGUOUS / candidates.len() as f32;
    candidates.into_iter().map(|n| (n, confidence)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Span, node_id};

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
        let from_py = call_in("a.py", "main", "new", Some("m.Parser"));
        assert_eq!(found(&dotted, from_py), [("b.py::Parser.new".into(), CONFIDENCE_QUALIFIED)]);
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

    #[test]
    fn names_resolve_only_within_their_language_family() {
        let nodes = [key("web/util.ts", "open", NodeKind::Function), key("web/legacy.js", "helper", NodeKind::Function)];
        assert!(found(&nodes, call_in("py/app.py", "main", "open", None)).is_empty(), "a Python builtin is not a TS function");
        assert_eq!(found(&nodes, call_in("web/main.ts", "main", "helper", None)), [("web/legacy.js::helper".into(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn a_default_import_means_the_symbol_it_names() {
        let nodes = [key("util.ts", "helper", NodeKind::Function), key("other.ts", "helper", NodeKind::Function)];
        let refs = [import("main.ts", "helper", "./util", Some("default")), call_in("main.ts", "main", "helper", None)];
        assert_eq!(edges(&nodes, &refs), [("main.ts::main".into(), "util.ts::helper".into(), CONFIDENCE_IMPORT)]);
    }

    #[test]
    fn a_name_the_module_re_exports_falls_back_to_the_other_steps() {
        // pkg/__init__.py does `from .util import helper`; main.py does `from pkg import helper`.
        let nodes = [key("pkg/__init__.py", "setup", NodeKind::Function), key("pkg/util.py", "helper", NodeKind::Function)];
        let refs = [import("main.py", "helper", "pkg", Some("helper")), call_in("main.py", "main", "helper", None)];
        assert_eq!(edges(&nodes, &refs), [("main.py::main".into(), "pkg/util.py::helper".into(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn a_whole_module_import_reaches_its_submodules() {
        let nodes = [
            key("pkg/__init__.py", "setup", NodeKind::Function),
            key("pkg/util.py", "helper", NodeKind::Function),
            key("other/util.py", "helper", NodeKind::Function),
        ];
        let refs = [import("main.py", "pkg", "pkg", None), call_in("main.py", "main", "helper", Some("pkg.util"))];
        assert_eq!(edges(&nodes, &refs), [("main.py::main".into(), "pkg/util.py::helper".into(), CONFIDENCE_IMPORT)]);
    }

    #[test]
    fn a_call_on_self_is_a_method_not_an_imported_function() {
        let nodes = [key("util.py", "parse", NodeKind::Function), key("base.py", "Base.parse", NodeKind::Method)];
        let refs = [import("child.py", "parse", ".util", Some("parse")), call_in("child.py", "Child.run", "parse", Some("self"))];
        assert_eq!(edges(&nodes, &refs), [("child.py::Child.run".into(), "base.py::Base.parse".into(), CONFIDENCE_UNIQUE)]);
    }

    #[test]
    fn a_module_glob_imported_twice_is_still_one_candidate() {
        let nodes = [key("src/lib.rs", "run", NodeKind::Function), key("src/net.rs", "connect", NodeKind::Function)];
        let glob = |line| RawRef { line, ..import("src/a.rs", Import::GLOB, "crate::net", None) };
        let refs = [glob(1), glob(9), call_in("src/a.rs", "main", "connect", None)];
        assert_eq!(edges(&nodes, &refs), [("src/a.rs::main".into(), "src/net.rs::connect".into(), CONFIDENCE_GLOB_IMPORT)]);
    }

    fn node(file: &str, qual_name: &str, kind: NodeKind) -> Node {
        let NodeKey { id, kind, name, qual_name, file } = key(file, qual_name, kind);
        let span = Span { start_line: 1, end_line: 1, start_byte: 0, end_byte: 1 };
        Node { id, kind, name, qual_name, file, span, signature: String::new(), doc: None }
    }

    /// An index as the resolver sees it.
    #[derive(Clone)]
    struct Repo {
        nodes: Vec<Node>,
        refs: Vec<RawRef>,
    }

    impl Repo {
        fn full(&self) -> Vec<Edge> {
            let keys: Vec<NodeKey> = self
                .nodes
                .iter()
                .map(|n| NodeKey { id: n.id.clone(), kind: n.kind, name: n.name.clone(), qual_name: n.qual_name.clone(), file: n.file.clone() })
                .collect();
            resolve(&keys, &self.refs, &Languages::all())
        }

        /// This index with `file`'s nodes and references replaced.
        fn with_file(&self, file: &str, nodes: Vec<Node>, refs: Vec<RawRef>) -> Repo {
            let mut after = self.clone();
            after.nodes.retain(|n| n.file != file);
            after.refs.retain(|r| r.file != file);
            after.nodes.extend(nodes);
            after.refs.extend(refs);
            after
        }

        /// The files with nodes or references.
        fn files(&self) -> HashSet<&str> {
            self.nodes.iter().map(|n| n.file.as_str()).chain(self.refs.iter().map(|r| r.file.as_str())).collect()
        }
    }

    /// Replace `file` in `before`, resolve incrementally, and check it against a full resolve.
    /// Returns the edges after, as (from, to, confidence).
    fn incremental(before: &Repo, file: &str, nodes: Vec<Node>, refs: Vec<RawRef>) -> Vec<(String, String, f32)> {
        let langs = Languages::all();
        let all = Changes { full: true, ..Changes::default() };
        let old = resolve_changed(&before.nodes, &before.refs, Vec::new(), &all, &langs);
        assert_eq!(old, before.full());
        let after = before.with_file(file, nodes, refs);
        assert_eq!(before.files(), after.files(), "a changed file set would be a full resolve");
        let names = before.nodes.iter().chain(&after.nodes).filter(|n| n.file == file).map(|n| n.name.clone()).collect();
        let changes = Changes { full: false, files: HashSet::from([file.to_string()]), names, ..Changes::default() };
        let got = resolve_changed(&after.nodes, &after.refs, old, &changes, &langs);
        assert_eq!(got, after.full());
        got.into_iter().map(|e| (e.from, e.to, e.confidence)).collect()
    }

    fn edge(from: &str, to: &str, confidence: f32) -> (String, String, f32) {
        (from.to_string(), to.to_string(), confidence)
    }

    #[test]
    fn resolve_changed_equals_a_full_resolve() {
        use NodeKind::{Function, Method};
        let base = Repo {
            nodes: vec![node("a.rs", "main", Function), node("b.rs", "helper", Function), node("c.rs", "other", Function)],
            refs: vec![call_in("a.rs", "main", "helper", None), call_in("c.rs", "other", "main", None)],
        };
        let untouched = edge("c.rs::other", "a.rs::main", CONFIDENCE_UNIQUE);

        // Rename a function another file calls: the old edge goes.
        assert_eq!(incremental(&base, "b.rs", vec![node("b.rs", "helper2", Function)], vec![]), std::slice::from_ref(&untouched));
        // With a caller already waiting for the new name, it gets a unique edge.
        let calls_new = Repo { refs: [base.refs.clone(), vec![call_in("c.rs", "other", "helper2", None)]].concat(), ..base.clone() };
        assert_eq!(
            incremental(&calls_new, "b.rs", vec![node("b.rs", "helper2", Function)], vec![]),
            [untouched.clone(), edge("c.rs::other", "b.rs::helper2", CONFIDENCE_UNIQUE)]
        );

        // A second function of that name: unique becomes ambiguous in an untouched file.
        let half = CONFIDENCE_AMBIGUOUS / 2.0;
        let second = vec![node("c.rs", "other", Function), node("c.rs", "helper", Function)];
        let got = incremental(&base, "c.rs", second, vec![]);
        assert_eq!(got, [edge("a.rs::main", "b.rs::helper", half), edge("a.rs::main", "c.rs::helper", half)]);

        // A file loses its only caller.
        let got = incremental(&base, "a.rs", vec![node("a.rs", "main", Function)], vec![]);
        assert_eq!(got, std::slice::from_ref(&untouched));

        // The reference's name is only the import's alias: `use crate::util::helper as h; h()`.
        let aliased = Repo {
            nodes: vec![node("src/a.rs", "main", Function), node("src/util.rs", "helper", Function), node("src/lib.rs", "run", Function)],
            refs: vec![import("src/a.rs", "h", "crate::util", Some("helper")), call_in("src/a.rs", "main", "h", None)],
        };
        assert_eq!(aliased.full().len(), 1);
        assert!(incremental(&aliased, "src/util.rs", vec![node("src/util.rs", "helper2", Function)], vec![]).is_empty());
        let broken = aliased.with_file("src/util.rs", vec![node("src/util.rs", "helper2", Function)], vec![]);
        let got = incremental(&broken, "src/util.rs", vec![node("src/util.rs", "helper", Function)], vec![]);
        assert_eq!(got, [edge("src/a.rs::main", "src/util.rs::helper", CONFIDENCE_IMPORT)]);

        // A method changes kind: a call on a value no longer means it.
        let methods = Repo {
            nodes: vec![node("a.py", "main", Function), node("b.py", "Parser.parse", Method)],
            refs: vec![call_in("a.py", "main", "parse", Some("p"))],
        };
        assert_eq!(methods.full().len(), 1);
        assert!(incremental(&methods, "b.py", vec![node("b.py", "Parser.parse", Function)], vec![]).is_empty());

        // An edit that changes nothing.
        let got = incremental(&base, "a.rs", vec![node("a.rs", "main", Function)], vec![call_in("a.rs", "main", "helper", None)]);
        assert_eq!(got, [edge("a.rs::main", "b.rs::helper", CONFIDENCE_UNIQUE), untouched]);
    }
}
