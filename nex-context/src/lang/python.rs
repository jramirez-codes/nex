//! Python.
//!
//! - `signature`: the `def`/`class` line without its `:`, after any decorators.
//! - `doc`: a function's or class's docstring; for anything else the `#` comments above it.
//! - `imports`: `import` and `from … import` statements, wherever they are.
//! - `module_files`: relative modules from the importing file, absolute ones by path suffix.

use tree_sitter::Node;

use crate::lang::modules::{join, parent};
use crate::lang::{FileSet, Language, common};
use crate::model::Import;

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

    fn signature(&self, def: Node<'_>, src: &[u8]) -> String {
        let mut sig = common::signature(def, src);
        if !matches!(def.kind(), "function_definition" | "class_definition") {
            return sig;
        }
        // A comment after the `:` comes before the body, so it is still on the end.
        let mut cursor = def.walk();
        let comments: Vec<_> = def.children(&mut cursor).filter(|n| n.kind() == "comment").collect();
        for comment in comments.into_iter().rev() {
            if let Some(rest) = sig.strip_suffix(&collapse(text(comment, src))) {
                sig = rest.trim_end().to_string();
            }
        }
        let sig = sig.strip_suffix(':').unwrap_or(&sig).trim();
        let Some(decorated) = def.parent().filter(|p| p.kind() == "decorated_definition") else {
            return sig.to_string();
        };
        let mut cursor = decorated.walk();
        let mut parts: Vec<String> = decorated.named_children(&mut cursor).filter(|n| n.kind() == "decorator").map(|n| decorator(n, src)).collect();
        parts.push(sig.to_string());
        parts.join(" ")
    }

    fn doc(&self, def: Node<'_>, src: &[u8]) -> Option<String> {
        if matches!(def.kind(), "function_definition" | "class_definition") {
            return docstring(def, src);
        }
        let statement = def.parent().filter(|p| p.kind() == "expression_statement").unwrap_or(def);
        common::doc_comment(statement, src)
    }

    fn imports(&self, root: Node<'_>, src: &[u8]) -> Vec<Import> {
        let mut imports = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            match node.kind() {
                "import_statement" | "import_from_statement" => statement_imports(node, src, &mut imports),
                _ => {
                    // Reversed, so statements come off the stack in source order.
                    let mut cursor = node.walk();
                    let children: Vec<_> = node.named_children(&mut cursor).collect();
                    stack.extend(children.into_iter().rev());
                }
            }
        }
        imports.sort_by_key(|i| i.line);
        imports
    }

    fn module_files(&self, from: &str, module: &str, files: &FileSet) -> Vec<String> {
        let rest = module.trim_start_matches('.');
        let dots = module.len() - rest.len();
        let path = rest.replace('.', "/");
        if dots > 0 {
            return relative_module(from, dots, &path, files).into_iter().collect();
        }
        if path.is_empty() {
            return Vec::new();
        }
        // By suffix, so a `src/` layout works, but only under a directory that is a source root
        // rather than a package itself: `import types` (the standard library's) must not mean
        // `myapp/types.py` when `myapp/` has an `__init__.py`.
        let mut found = files.with_suffix(&path, &["py", "pyi"]);
        found.extend(files.with_suffix(&format!("{path}/__init__"), &["py", "pyi"]));
        found.retain(|f| {
            // How many trailing segments of `f` the module covers; what is left is the root.
            let depth = path.split('/').count() + usize::from(crate::lang::modules::stem(f) == "__init__");
            let root = f.rsplitn(depth + 1, '/').nth(depth).unwrap_or("");
            root.is_empty() || !["py", "pyi"].iter().any(|ext| files.contains(&format!("{root}/__init__.{ext}")))
        });
        found.sort();
        found.dedup();
        found
    }
}

fn text<'s>(node: Node<'_>, src: &'s [u8]) -> &'s str {
    std::str::from_utf8(&src[node.byte_range()]).unwrap_or_default()
}

/// `text` with runs of whitespace collapsed to one space.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A decorator's text, without the comment the grammar may put inside it.
fn decorator(node: Node<'_>, src: &[u8]) -> String {
    let mut cursor = node.walk();
    let end = node.children(&mut cursor).filter(|n| n.kind() != "comment").last().map_or(node.end_byte(), |n| n.end_byte());
    collapse(std::str::from_utf8(&src[node.start_byte()..end]).unwrap_or_default())
}

/// The docstring of function or class `def`: its body's first statement, if that is a lone
/// string.
fn docstring(def: Node<'_>, src: &[u8]) -> Option<String> {
    let body = def.child_by_field_name("body")?;
    let mut cursor = body.walk();
    let first = body.named_children(&mut cursor).find(|n| n.kind() != "comment")?;
    if first.kind() != "expression_statement" || first.named_child_count() != 1 {
        return None;
    }
    let string = first.named_child(0).filter(|n| n.kind() == "string")?;
    let literal = text(string, src).trim_start_matches(|c: char| "rRuUbBfF".contains(c));
    let quote = ["\"\"\"", "'''", "\"", "'"].into_iter().find(|q| literal.starts_with(q))?;
    let doc = clean_doc(literal.strip_prefix(quote)?.strip_suffix(quote)?);
    (!doc.is_empty()).then_some(doc)
}

/// Python's `inspect.cleandoc`: the first line loses its indentation, the others what they have
/// in common, and blank lines at either end go.
fn clean_doc(doc: &str) -> String {
    let indent = |line: &str| line.len() - line.trim_start_matches([' ', '\t']).len();
    let common = doc.lines().skip(1).filter(|l| !l.trim().is_empty()).map(indent).min().unwrap_or(0);
    let lines: Vec<&str> = doc
        .lines()
        .enumerate()
        .map(|(i, line)| {
            if line.trim().is_empty() {
                ""
            } else if i == 0 {
                line.trim()
            } else {
                line.get(common..).unwrap_or_default().trim_end()
            }
        })
        .collect();
    lines.join("\n").trim_matches('\n').to_string()
}

/// The imports one `import` or `from … import` statement makes.
fn statement_imports(node: Node<'_>, src: &[u8], out: &mut Vec<Import>) {
    let line = node.start_position().row as u32 + 1;
    let squeeze = |n: Node<'_>| text(n, src).split_whitespace().collect::<String>();
    let from = node.child_by_field_name("module_name").map(squeeze);
    let mut cursor = node.walk();
    for name in node.children_by_field_name("name", &mut cursor) {
        let (name, alias) = match name.kind() {
            "aliased_import" => match (name.child_by_field_name("name"), name.child_by_field_name("alias")) {
                (Some(name), Some(alias)) => (squeeze(name), Some(squeeze(alias))),
                _ => continue,
            },
            _ => (squeeze(name), None),
        };
        let local = alias.unwrap_or_else(|| name.clone());
        out.push(match &from {
            Some(module) => Import { local, module: module.clone(), symbol: Some(name), line },
            None => Import { local, module: name, symbol: None, line },
        });
    }
    if let Some(module) = from {
        let mut cursor = node.walk();
        if node.named_children(&mut cursor).any(|n| n.kind() == "wildcard_import") {
            out.push(Import { local: Import::GLOB.to_string(), module, symbol: None, line });
        }
    }
}

/// The file of relative module `path` (`/`-separated, maybe empty) written with `dots` leading
/// dots in file `from`: one dot is `from`'s directory, each further one its parent.
fn relative_module(from: &str, dots: usize, path: &str, files: &FileSet) -> Option<String> {
    let mut base = parent(from).to_string();
    for _ in 1..dots {
        // `join` stays at the root rather than failing when there is nothing left to leave.
        if base.is_empty() {
            return None;
        }
        base = join(&base, "..")?;
    }
    let target = join(&base, path)?;
    let init = join(&target, "__init__")?;
    let package = [format!("{init}.py"), format!("{init}.pyi")];
    if path.is_empty() {
        files.first_of(&package)
    } else {
        files.first_of(&[format!("{target}.py"), format!("{target}.pyi"), package[0].clone(), package[1].clone()])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> tree_sitter::Tree {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Python.grammar()).unwrap();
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

    fn doc(src: &str, kind: &str) -> Option<String> {
        let tree = parse(src);
        Python.doc(find(tree.root_node(), kind).unwrap(), src.as_bytes())
    }

    fn sig(src: &str, kind: &str) -> String {
        let tree = parse(src);
        Python.signature(find(tree.root_node(), kind).unwrap(), src.as_bytes())
    }

    fn imports(src: &str) -> Vec<(String, String, Option<String>)> {
        Python.imports(parse(src).root_node(), src.as_bytes()).into_iter().map(|i| (i.local, i.module, i.symbol)).collect()
    }

    fn imp(local: &str, module: &str, symbol: Option<&str>) -> (String, String, Option<String>) {
        (local.into(), module.into(), symbol.map(String::from))
    }

    #[test]
    fn absolute_modules_are_found_under_source_roots_only() {
        let files = FileSet::new(["myapp/__init__.py", "myapp/types.py", "src/pkg/__init__.py", "src/pkg/util.py", "lib.py"]);
        let m = |module: &str| Python.module_files("main.py", module, &files);
        assert!(m("types").is_empty(), "the standard library's types is not a module inside the myapp package");
        assert_eq!(m("myapp.types"), ["myapp/types.py"]);
        assert_eq!(m("pkg.util"), ["src/pkg/util.py"]);
        assert_eq!(m("pkg"), ["src/pkg/__init__.py"]);
        assert_eq!(m("lib"), ["lib.py"]);
    }

    #[test]
    fn import_statements_become_imports() {
        assert_eq!(imports("import os"), [imp("os", "os", None)]);
        assert_eq!(imports("import os.path as p"), [imp("p", "os.path", None)]);
        assert_eq!(imports("import a.b"), [imp("a.b", "a.b", None)]);
        assert_eq!(imports("from .util import helper, MAX as M"), [imp("helper", ".util", Some("helper")), imp("M", ".util", Some("MAX"))]);
        assert_eq!(imports("from . import util"), [imp("util", ".", Some("util"))]);
        assert_eq!(imports("from ..pkg.x import *"), [imp("*", "..pkg.x", None)]);
        assert_eq!(imports("from pkg import (a, b)"), [imp("a", "pkg", Some("a")), imp("b", "pkg", Some("b"))]);
        assert_eq!(imports("def f():\n    import a\nimport b"), [imp("a", "a", None), imp("b", "b", None)]);
    }

    #[test]
    fn module_paths_name_files() {
        let files = FileSet::new(["pkg/__init__.py", "pkg/util.py", "pkg/sub/__init__.py", "pkg/sub/x.py", "src/lib/core.py", "main.py"]);
        let m = |from: &str, module: &str| Python.module_files(from, module, &files);
        assert_eq!(m("pkg/sub/x.py", "..util"), ["pkg/util.py"]);
        assert_eq!(m("pkg/sub/x.py", "."), ["pkg/sub/__init__.py"]);
        assert_eq!(m("pkg/sub/x.py", ".."), ["pkg/__init__.py"]);
        assert_eq!(m("pkg/util.py", ".sub"), ["pkg/sub/__init__.py"]);
        assert_eq!(m("main.py", "pkg.util"), ["pkg/util.py"]);
        assert_eq!(m("main.py", "pkg"), ["pkg/__init__.py"]);
        assert_eq!(m("main.py", "lib.core"), ["src/lib/core.py"]);
        assert_eq!(m("main.py", ".pkg"), ["pkg/__init__.py"]);
        assert!(m("main.py", "os").is_empty());
        assert!(m("main.py", "...x").is_empty());
        assert!(m("main.py", "..main").is_empty());
    }

    #[test]
    fn docstrings_are_cleaned() {
        let src = "def f():\n    \"\"\"\n    One.\n\n        Indented.\n    Two.\n    \"\"\"\n";
        assert_eq!(doc(src, "function_definition").as_deref(), Some("One.\n\n    Indented.\nTwo."));
        assert_eq!(doc("def f():\n    r'''Raw \\d.'''\n", "function_definition").as_deref(), Some("Raw \\d."));
        assert_eq!(doc("class C:\n    # Lead.\n    \"A class.\"\n", "class_definition").as_deref(), Some("A class."));
        assert_eq!(doc("# Above.\ndef f():\n    pass\n", "function_definition"), None);
        assert_eq!(doc("def f():\n    \"\"\"  \"\"\"\n", "function_definition"), None);
        assert_eq!(doc("# Above.\nx = 1\n", "assignment").as_deref(), Some("Above."));
    }

    #[test]
    fn signatures_have_decorators_and_no_body() {
        let method = "class C:\n    @property\n    def size(self) -> int:\n        return 1\n";
        assert_eq!(sig(method, "function_definition"), "@property def size(self) -> int");
        assert_eq!(sig("@staticmethod  # why\n@cache\ndef f():\n    pass\n", "function_definition"), "@staticmethod @cache def f()");
        assert_eq!(sig("def f(\n    a: int,\n    b: str\n) -> None:\n    pass\n", "function_definition"), "def f( a: int, b: str ) -> None");
        assert_eq!(sig("def f() -> int:  # noqa\n    return 1\n", "function_definition"), "def f() -> int");
        assert_eq!(sig("class Parser(Greeter):\n    pass\n", "class_definition"), "class Parser(Greeter)");
        assert_eq!(sig("MAX_DEPTH = 8\n", "assignment"), "MAX_DEPTH = 8");
    }

    #[test]
    fn module_level_assignments_are_definitions() {
        let src = "MAX = 1\nsize: int = 2\nAlias: TypeAlias = int\nOther: typing.TypeAlias = str\ntype P[T] = list[T]\ndef f():\n    LOCAL = 1\n";
        let index = crate::index::extract::extract("a.py", src.as_bytes(), &Python).unwrap();
        let got: Vec<_> = index.nodes.iter().map(|n| (n.name.as_str(), n.kind.as_str())).collect();
        assert_eq!(
            got,
            [("MAX", "constant"), ("size", "variable"), ("Alias", "type_alias"), ("Other", "type_alias"), ("P", "type_alias"), ("f", "function")]
        );
    }
}
