//! Go.
//!
//! - `signature`: a function without its body; a struct or interface as `type X struct`.
//! - `doc`: the comments above a definition, or above the declaration grouping it.
//! - `receiver`: the type a method is declared on, without `*` and type arguments.
//! - `imports`: each `import` spec, bound to its alias or the package's default name.
//! - `module_files`: the `.go` files of the import path's directory. When a `go.mod` covers the
//!   importing file ([`read_go_modules`]), that is the directory under the known module with the
//!   longest path that starts the import path, else the importing module's `vendor/<path>`, else
//!   nothing (a third-party package never matches a repository folder by name). When none covers
//!   it (a GOPATH-style tree), it is the directory the longest tail of the import path names.
//!   `go.mod` is not an indexed file: editing only it takes effect at the next re-resolve.

use std::collections::BTreeSet;
use std::path::Path;

use tree_sitter::Node;

use crate::lang::common::{self, line, named_children, node_text};
use crate::lang::modules::{join, parent};
use crate::lang::{FileSet, Language};
use crate::model::Import;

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

    fn signature(&self, def: Node<'_>, src: &[u8]) -> String {
        // None of the specs has a `body` field, so `common::signature` collapses them whole.
        let text = || common::signature(def, src);
        let keyword = match def.kind() {
            "type_spec" => {
                let kind = def.child_by_field_name("type").map(|t| t.kind());
                let name = def.child_by_field_name("name").map(|n| node_text(n, src));
                match (name, kind) {
                    (Some(name), Some("struct_type")) => return format!("type {name} struct"),
                    (Some(name), Some("interface_type")) => return format!("type {name} interface"),
                    _ => "type",
                }
            }
            "type_alias" => "type",
            "const_spec" => "const",
            "var_spec" => "var",
            _ => return text(),
        };
        format!("{keyword} {}", text())
    }

    fn doc(&self, def: Node<'_>, src: &[u8]) -> Option<String> {
        common::comments_above(def, src, |_| true).or_else(|| common::comments_above(declaration(def)?, src, |_| true))
    }

    fn receiver(&self, def: Node<'_>, src: &[u8]) -> Option<String> {
        if def.kind() != "method_declaration" {
            return None;
        }
        let list = def.child_by_field_name("receiver")?;
        let parameter = named_children(list).into_iter().find(|n| n.kind() == "parameter_declaration")?;
        let mut ty = parameter.child_by_field_name("type")?;
        if ty.kind() == "pointer_type" {
            ty = ty.named_child(0)?;
        }
        if ty.kind() == "generic_type" {
            ty = ty.child_by_field_name("type")?;
        }
        (ty.kind() == "type_identifier").then(|| node_text(ty, src))
    }

    fn imports(&self, root: Node<'_>, src: &[u8]) -> Vec<Import> {
        let mut imports = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node.kind() == "import_spec" {
                imports.extend(import(node, src));
                continue;
            }
            stack.extend(named_children(node));
        }
        imports.sort_by_key(|i| i.line);
        imports
    }

    fn module_files(&self, from: &str, module: &str, files: &FileSet) -> Vec<String> {
        // The standard library is never in the repository, however its packages are named:
        // `log` must not mean some `internal/log/`.
        let first = module.split('/').next().unwrap_or_default();
        if !first.contains('.') && STD_ROOTS.contains(&first) {
            return Vec::new();
        }
        // Decided per importing file: one go.mod elsewhere in the repository says nothing about
        // a GOPATH-style tree beside it.
        let Some(home) = home_module(from, files) else {
            return files.dirs_with_longest_suffix(module).iter().flat_map(|dir| files.in_dir(dir, &["go"])).collect();
        };
        let in_go_files = |dir: &str| files.in_dir(dir, &["go"]);
        if let Some(dir) = module_dir(module, files) {
            return in_go_files(&dir);
        }
        // Not a module in the repository: its vendored copy, if the importing module has one.
        join(home, &format!("vendor/{module}")).map(|dir| in_go_files(&dir)).unwrap_or_default()
    }

    fn directory_is_module(&self) -> bool {
        true
    }
}

/// The first segments of the standard library's import paths (`net` for `net/http`), and cgo's
/// `C`.
const STD_ROOTS: &[&str] = &[
    "C",
    "archive",
    "bufio",
    "builtin",
    "bytes",
    "cmp",
    "compress",
    "container",
    "context",
    "crypto",
    "database",
    "debug",
    "embed",
    "encoding",
    "errors",
    "expvar",
    "flag",
    "fmt",
    "go",
    "hash",
    "html",
    "image",
    "index",
    "io",
    "iter",
    "log",
    "maps",
    "math",
    "mime",
    "net",
    "os",
    "path",
    "plugin",
    "reflect",
    "regexp",
    "runtime",
    "slices",
    "sort",
    "strconv",
    "strings",
    "structs",
    "sync",
    "syscall",
    "testing",
    "text",
    "time",
    "unicode",
    "unique",
    "unsafe",
    "weak",
];

/// The directory of package `import` in the known module whose path is the longest prefix of it
/// (as Go picks between nested modules); `None` when it is in none of them.
fn module_dir(import: &str, files: &FileSet) -> Option<String> {
    let (dir, _, rest) = files
        .go_modules()
        .iter()
        .filter_map(|(dir, path)| {
            let rest = import.strip_prefix(path.as_str())?;
            let rest = if rest.is_empty() { rest } else { rest.strip_prefix('/')? };
            Some((dir, path, rest))
        })
        .max_by_key(|(_, path, _)| path.len())?;
    join(dir, rest)
}

/// The directory of the module `file` is in: the deepest known go.mod directory above it. `None`
/// when no go.mod covers it.
fn home_module<'f>(file: &str, files: &'f FileSet) -> Option<&'f str> {
    let dir = parent(file);
    files
        .go_modules()
        .iter()
        .map(|(module_dir, _)| module_dir.as_str())
        .filter(|m| m.is_empty() || dir == *m || dir.strip_prefix(*m).is_some_and(|rest| rest.starts_with('/')))
        .max_by_key(|m| m.len())
}

/// The module path a go.mod declares: its `module` directive (quotes, comments, and a trailing
/// `// ...` stripped). None when it has none.
pub fn go_mod_module(contents: &str) -> Option<String> {
    contents.lines().find_map(|line| {
        let line = line.split("//").next().unwrap_or_default();
        let mut words = line.split_whitespace();
        if words.next() != Some("module") {
            return None;
        }
        let path = words.next()?.trim_matches(['"', '`']);
        (!path.is_empty() && path != "(").then(|| path.to_string())
    })
}

/// The Go modules under `root`: for every directory holding indexed `.go` files in `files` and
/// each of its ancestors up to the root, a readable `<dir>/go.mod`'s module. Each directory is
/// read at most once.
pub fn read_go_modules(root: &Path, files: &FileSet) -> Vec<(String, String)> {
    let mut dirs = BTreeSet::new();
    for mut dir in files.dirs().filter(|dir| !files.in_dir(dir, &["go"]).is_empty()) {
        // A directory already there brought its ancestors with it.
        while dirs.insert(dir) && !dir.is_empty() {
            dir = parent(dir);
        }
    }
    dirs.into_iter()
        .filter_map(|dir| {
            let contents = std::fs::read_to_string(root.join(dir).join("go.mod")).ok()?;
            Some((dir.to_string(), go_mod_module(&contents)?))
        })
        .collect()
}

/// The `type`, `const` or `var` declaration a spec is in.
fn declaration(spec: Node<'_>) -> Option<Node<'_>> {
    if !matches!(spec.kind(), "type_spec" | "type_alias" | "const_spec" | "var_spec") {
        return None;
    }
    let mut parent = spec.parent()?;
    if parent.kind().ends_with("_spec_list") {
        parent = parent.parent()?;
    }
    matches!(parent.kind(), "type_declaration" | "const_declaration" | "var_declaration").then_some(parent)
}

/// The import one `import_spec` makes; none for a blank (`_`) import.
fn import(spec: Node<'_>, src: &[u8]) -> Option<Import> {
    let path = node_text(spec.child_by_field_name("path")?, src);
    let module = path.trim_matches(['"', '`']).to_string();
    let local = match spec.child_by_field_name("name") {
        Some(name) => match name.kind() {
            "blank_identifier" => return None,
            "dot" => Import::GLOB.to_string(),
            _ => node_text(name, src),
        },
        None => package_name(&module).to_string(),
    };
    Some(Import { local, module, symbol: None, line: line(spec) })
}

/// The name a package is by default bound to, guessed from its import path: `y` for
/// `github.com/x/y/v2`, `yaml` for `gopkg.in/yaml.v3`, `thing` for `github.com/a/go-thing`.
fn package_name(path: &str) -> &str {
    let mut segments = path.rsplit('/');
    let mut name = segments.next().unwrap_or(path);
    let is_version = name.strip_prefix('v').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if is_version {
        name = segments.next().unwrap_or(name);
    }
    let name = name.split('.').next().unwrap_or(name);
    name.strip_prefix("go-").unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::common::test_support::{find, parse};

    fn imports(src: &str) -> Vec<(String, String, Option<String>)> {
        let tree = parse(&Go, src);
        Go.imports(tree.root_node(), src.as_bytes()).into_iter().map(|i| (i.local, i.module, i.symbol)).collect()
    }

    fn imp(local: &str, module: &str) -> (String, String, Option<String>) {
        (local.into(), module.into(), None)
    }

    #[test]
    fn import_specs_become_imports() {
        assert_eq!(imports("package a\nimport \"fmt\""), [imp("fmt", "fmt")]);
        let grouped = r#"package a

import (
    u "example.com/m/util"
    . "example.com/m/dot"
    _ "example.com/m/blank"
    "github.com/x/y/v2"
    "gopkg.in/yaml.v3"
    "github.com/a/go-thing"
    `example.com/m/raw`
)
"#;
        assert_eq!(
            imports(grouped),
            [
                imp("u", "example.com/m/util"),
                imp("*", "example.com/m/dot"),
                imp("y", "github.com/x/y/v2"),
                imp("yaml", "gopkg.in/yaml.v3"),
                imp("thing", "github.com/a/go-thing"),
                imp("raw", "example.com/m/raw"),
            ]
        );
    }

    #[test]
    fn import_paths_name_package_directories() {
        let files = FileSet::new(["util/a.go", "util/b.go", "cmd/util/c.go", "parser/p.go", "main.go"]);
        let m = |module: &str| Go.module_files("main.go", module, &files);
        assert_eq!(m("example.com/m/parser"), ["parser/p.go"]);
        assert_eq!(m("example.com/m/cmd/util"), ["cmd/util/c.go"]);
        assert!(m("fmt").is_empty());
        let shadowed = FileSet::new(["internal/log/log.go", "net/http/h.go", "main.go"]);
        let m = |module: &str| Go.module_files("main.go", module, &shadowed);
        assert!(m("log").is_empty(), "the standard library's log is not internal/log");
        assert!(m("net/http").is_empty());
        assert_eq!(m("example.com/m/internal/log"), ["internal/log/log.go"]);
    }

    #[test]
    fn go_mod_names_its_module() {
        let module = |contents: &str| go_mod_module(contents);
        assert_eq!(module("module example.com/m\n").as_deref(), Some("example.com/m"));
        assert_eq!(module("module \"example.com/m\" // c\n").as_deref(), Some("example.com/m"));
        assert_eq!(module("// module no\ngo 1.22\n\nmodule example.com/m// c\n").as_deref(), Some("example.com/m"));
        assert_eq!(module("go 1.22\nrequire example.com/m v1.0.0\n"), None);
        assert_eq!(module(""), None);
    }

    #[test]
    fn known_modules_decide_what_an_import_names() {
        let paths = ["main.go", "util/a.go", "util/b.go", "sub/pkg/c.go"];
        let files = FileSet::new(paths).with_go_modules(vec![("".into(), "example.com/m".into())]);
        let m = |module: &str| Go.module_files("main.go", module, &files);
        assert_eq!(m("example.com/m/util"), ["util/a.go", "util/b.go"]);
        assert_eq!(m("example.com/m"), ["main.go"]);
        assert!(m("github.com/x/util").is_empty(), "a third-party package is not util/");
        assert!(m("example.com/mm/util").is_empty());
        assert!(m("example.com/m/nope").is_empty());

        let nested = FileSet::new(paths).with_go_modules(vec![("".into(), "example.com/m".into()), ("sub".into(), "example.com/sub".into())]);
        assert_eq!(Go.module_files("main.go", "example.com/sub/pkg", &nested), ["sub/pkg/c.go"]);
        assert_eq!(Go.module_files("main.go", "example.com/m/util", &nested), ["util/a.go", "util/b.go"]);
    }

    #[test]
    fn the_importing_files_module_decides_the_fallback() {
        let paths = ["svc/main.go", "legacy/main.go", "legacy/util/u.go", "svc/util/s.go"];
        let files = FileSet::new(paths).with_go_modules(vec![("svc".into(), "example.com/svc".into())]);
        // Covered by svc's go.mod: a third-party util is not a repository folder.
        assert!(Go.module_files("svc/main.go", "github.com/x/util", &files).is_empty());
        // Outside every module: GOPATH-style, by suffix as before.
        assert_eq!(Go.module_files("legacy/main.go", "github.com/x/legacy/util", &files), ["legacy/util/u.go"]);
        assert_eq!(Go.module_files("legacy/main.go", "example.com/svc/util", &files), ["svc/util/s.go"]);
    }

    #[test]
    fn the_longest_module_path_wins() {
        // The module with the longer path lives in the shallower directory.
        let files = FileSet::new(["a/b/x.go", "a/b/y/z/w.go", "c/z/v.go"])
            .with_go_modules(vec![("a/b".into(), "example.com/x".into()), ("c".into(), "example.com/x/y".into())]);
        assert_eq!(Go.module_files("a/b/x.go", "example.com/x/y/z", &files), ["c/z/v.go"]);
    }

    #[test]
    fn vendored_packages_resolve() {
        let files =
            FileSet::new(["main.go", "vendor/github.com/x/log/log.go", "log/l.go"]).with_go_modules(vec![("".into(), "example.com/m".into())]);
        assert_eq!(Go.module_files("main.go", "github.com/x/log", &files), ["vendor/github.com/x/log/log.go"]);
        assert!(Go.module_files("main.go", "github.com/y/log", &files).is_empty());
    }

    #[test]
    fn go_mods_are_read_from_go_directories_and_their_ancestors() {
        let dir = tempfile::tempdir().unwrap();
        for (path, contents) in [
            ("go.mod", "module example.com/m\n"),
            ("sub/go.mod", "module example.com/sub\n"),
            // No Go files here or below.
            ("docs/go.mod", "module example.com/docs\n"),
        ] {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, contents).unwrap();
        }
        let files = FileSet::new(["sub/pkg/c.go", "sub/pkg/deeper/d.go", "docs/a.md"]);
        let modules = FileSet::default().with_go_modules(read_go_modules(dir.path(), &files));
        assert_eq!(modules.go_modules(), [("sub".to_string(), "example.com/sub".to_string()), (String::new(), "example.com/m".to_string())]);
    }

    #[test]
    fn receivers_drop_pointers_and_type_arguments() {
        let receiver = |src: &str, kind: &str| {
            let tree = parse(&Go, src);
            Go.receiver(find(tree.root_node(), kind).unwrap(), src.as_bytes())
        };
        let method = |src| receiver(src, "method_declaration");
        assert_eq!(method("func (p *Parser) A() {}").as_deref(), Some("Parser"));
        assert_eq!(method("func (Parser) B() {}").as_deref(), Some("Parser"));
        assert_eq!(method("func (l *List[T]) C() {}").as_deref(), Some("List"));
        assert_eq!(receiver("func D() {}", "function_declaration"), None);
    }

    #[test]
    fn a_declarations_comment_documents_its_spec() {
        let doc = |src: &str| {
            let src = format!("package a\n\n{src}\n");
            let tree = parse(&Go, &src);
            Go.doc(find(tree.root_node(), "type_spec").unwrap(), src.as_bytes())
        };
        assert_eq!(doc("// A thing.\ntype A int").as_deref(), Some("A thing."));
        assert_eq!(doc("// Group.\ntype (\n\tA int\n)").as_deref(), Some("Group."));
        assert_eq!(doc("// Group.\ntype (\n\t// Own.\n\tA int\n)").as_deref(), Some("Own."));
        assert_eq!(doc("// Far.\n\ntype A int"), None);
    }
}
