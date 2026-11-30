//! Go.
//!
//! - `signature`: a function without its body; a struct or interface as `type X struct`.
//! - `doc`: the comments above a definition, or above the declaration grouping it.
//! - `receiver`: the type a method is declared on, without `*` and type arguments.
//! - `imports`: each `import` spec, bound to its alias or the package's default name.
//! - `module_files`: the `.go` files of the directory the import path ends in.

use tree_sitter::Node;

use crate::lang::{FileSet, Language, common};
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
        let mut cursor = list.walk();
        let parameter = list.named_children(&mut cursor).find(|n| n.kind() == "parameter_declaration")?;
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
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        imports.sort_by_key(|i| i.line);
        imports
    }

    fn module_files(&self, _from: &str, module: &str, files: &FileSet) -> Vec<String> {
        // The standard library is never in the repository, however its packages are named:
        // `log` must not mean some `internal/log/`.
        let first = module.split('/').next().unwrap_or_default();
        if !first.contains('.') && STD_ROOTS.contains(&first) {
            return Vec::new();
        }
        files.dirs_with_longest_suffix(module).iter().flat_map(|dir| files.in_dir(dir, &["go"])).collect()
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

fn node_text(node: Node<'_>, src: &[u8]) -> String {
    String::from_utf8_lossy(&src[node.byte_range()]).into_owned()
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
    Some(Import { local, module, symbol: None, line: spec.start_position().row as u32 + 1 })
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

    fn parse(src: &str) -> tree_sitter::Tree {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Go.grammar()).unwrap();
        parser.parse(src, None).unwrap()
    }

    /// The first node of kind `kind`, in source order.
    fn find<'t>(node: Node<'t>, kind: &str) -> Option<Node<'t>> {
        if node.kind() == kind {
            return Some(node);
        }
        let mut cursor = node.walk();
        node.named_children(&mut cursor).find_map(|child| find(child, kind))
    }

    fn imports(src: &str) -> Vec<(String, String, Option<String>)> {
        let tree = parse(src);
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
    fn receivers_drop_pointers_and_type_arguments() {
        let receiver = |src: &str, kind: &str| {
            let tree = parse(src);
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
            let tree = parse(&src);
            Go.doc(find(tree.root_node(), "type_spec").unwrap(), src.as_bytes())
        };
        assert_eq!(doc("// A thing.\ntype A int").as_deref(), Some("A thing."));
        assert_eq!(doc("// Group.\ntype (\n\tA int\n)").as_deref(), Some("Group."));
        assert_eq!(doc("// Group.\ntype (\n\t// Own.\n\tA int\n)").as_deref(), Some("Own."));
        assert_eq!(doc("// Far.\n\ntype A int"), None);
    }
}
