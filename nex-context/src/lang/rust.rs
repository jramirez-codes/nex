//! Rust.

use crate::lang::modules::{file_name, parent, stem};
use crate::lang::{FileSet, Language, common};
use crate::model::Import;

pub struct Rust;

/// This file's languages, for the registry.
pub fn languages() -> Vec<Box<dyn Language>> {
    vec![Box::new(Rust)]
}

impl Language for Rust {
    fn id(&self) -> &'static str {
        "rust"
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_rust::LANGUAGE.into()
    }

    fn tags_query(&self) -> &'static str {
        include_str!("queries/rust.scm")
    }

    fn doc(&self, def: tree_sitter::Node<'_>, src: &[u8]) -> Option<String> {
        outer_doc(def, src)
    }

    fn imports(&self, root: tree_sitter::Node<'_>, src: &[u8]) -> Vec<Import> {
        let mut imports = Vec::new();
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if node.kind() == "use_declaration" {
                if let Some(arg) = node.child_by_field_name("argument") {
                    use_tree(arg, "", src, node.start_position().row as u32 + 1, &mut imports);
                }
                continue;
            }
            let mut cursor = node.walk();
            stack.extend(node.named_children(&mut cursor));
        }
        imports.sort_by_key(|i| i.line);
        imports
    }

    fn module_files(&self, from: &str, module: &str, files: &FileSet) -> Vec<String> {
        module_file(from, module, files).into_iter().collect()
    }
}

/// The imports one use tree (`a::b`, `a::{b, c as d}`, `a::*`) under path `prefix` makes.
fn use_tree(node: tree_sitter::Node<'_>, prefix: &str, src: &[u8], line: u32, out: &mut Vec<Import>) {
    let text = |n: tree_sitter::Node<'_>| String::from_utf8_lossy(&src[n.byte_range()]).split_whitespace().collect::<String>();
    let join = |path: &str| {
        if prefix.is_empty() {
            path.to_string()
        } else if path.is_empty() {
            prefix.to_string()
        } else {
            format!("{prefix}::{path}")
        }
    };
    // A path `a::b::c` → (module `a::b`, symbol `c`); a lone `c` → (``, `c`).
    let split = |path: &str| -> (String, String) {
        let full = join(path);
        match full.rsplit_once("::") {
            Some((module, name)) => (module.to_string(), name.to_string()),
            None => (String::new(), full),
        }
    };
    let import = |module: String, symbol: String, local: String| {
        // `use a::{self}` imports module `a`; `use foo;` (an external crate) and `use a::b;` are
        // both a symbol `b` of module `a`, which the resolver also tries as module `a::b`.
        if symbol == "self" {
            let local = if local == "self" { file_name_of_path(&module).to_string() } else { local };
            Import { local, module, symbol: None, line }
        } else {
            Import { local, module, symbol: Some(symbol), line }
        }
    };
    match node.kind() {
        "identifier" | "scoped_identifier" | "self" | "crate" | "super" | "metavariable" => {
            let (module, symbol) = split(&text(node));
            if !module.is_empty() || symbol == "self" {
                out.push(import(module, symbol.clone(), symbol));
            } else {
                // `use serde;`: the crate itself.
                out.push(Import { local: symbol.clone(), module: symbol, symbol: None, line });
            }
        }
        "use_as_clause" => {
            let (Some(path), Some(alias)) = (node.child_by_field_name("path"), node.child_by_field_name("alias")) else {
                return;
            };
            let (module, symbol) = split(&text(path));
            if module.is_empty() && symbol != "self" {
                out.push(Import { local: text(alias), module: symbol, symbol: None, line });
            } else {
                out.push(import(module, symbol, text(alias)));
            }
        }
        "scoped_use_list" => {
            let prefix = node.child_by_field_name("path").map(|p| join(&text(p))).unwrap_or_else(|| prefix.to_string());
            if let Some(list) = node.child_by_field_name("list") {
                use_tree(list, &prefix, src, line, out);
            }
        }
        "use_list" => {
            let mut cursor = node.walk();
            for item in node.named_children(&mut cursor) {
                use_tree(item, prefix, src, line, out);
            }
        }
        "use_wildcard" => {
            let path = text(node);
            let path = path.trim_end_matches('*').trim_end_matches("::");
            out.push(Import { local: Import::GLOB.to_string(), module: join(path), symbol: None, line });
        }
        _ => {}
    }
}

/// The last segment of a Rust path: `util` for `crate::util`.
fn file_name_of_path(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

/// Whether `file` is a crate root or a `mod.rs`, whose child modules sit next to it rather than
/// in a directory named after it.
fn owns_its_directory(file: &str) -> bool {
    matches!(file_name(file), "lib.rs" | "main.rs" | "mod.rs")
}

/// The directory module `file`'s child modules are in: `src` for `src/lib.rs` and
/// `src/mod.rs`, `src/util` for `src/util.rs`.
fn children_dir(file: &str) -> String {
    if owns_its_directory(file) {
        parent(file).to_string()
    } else if parent(file).is_empty() {
        stem(file).to_string()
    } else {
        format!("{}/{}", parent(file), stem(file))
    }
}

/// The file of child module `name` of module `file`.
fn child(file: &str, name: &str, files: &FileSet) -> Option<String> {
    let dir = children_dir(file);
    let base = if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
    files.first_of(&[format!("{base}.rs"), format!("{base}/mod.rs")])
}

/// The file of the module `file` is a child of.
fn parent_module(file: &str, files: &FileSet) -> Option<String> {
    let dir = if owns_its_directory(file) { parent(parent(file)) } else { parent(file) };
    let in_dir = |name: &str| if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
    let own = if owns_its_directory(file) { parent(file) } else { dir };
    files.first_of(&[in_dir("mod.rs"), in_dir("lib.rs"), in_dir("main.rs"), format!("{own}.rs")]).filter(|p| p != file)
}

/// The crate root (`lib.rs` or `main.rs`) of the crate `file` is in: the nearest one in its
/// directory or above.
fn crate_root(file: &str, files: &FileSet) -> Option<String> {
    let mut dir = parent(file);
    loop {
        let in_dir = |name: &str| if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") };
        if let Some(root) = files.first_of(&[in_dir("lib.rs"), in_dir("main.rs")]) {
            return Some(root);
        }
        if dir.is_empty() {
            return None;
        }
        dir = parent(dir);
    }
}

/// The file module path `module` names from `from`: `crate::a::b` from the crate root,
/// `self::a` and `super::a` from `from`'s module, and a path starting with a plain name from
/// `from`'s module, else from the crate root (where `mod a;` puts it). Inline `mod` blocks are
/// not files, so a path through one names nothing.
fn module_file(from: &str, module: &str, files: &FileSet) -> Option<String> {
    let mut segments = module.split("::").filter(|s| !s.is_empty()).peekable();
    let mut current = match segments.peek().copied() {
        Some("crate") => {
            segments.next();
            crate_root(from, files)?
        }
        Some("self" | "super") | None => from.to_string(),
        Some(first) => {
            if child(from, first, files).is_some() {
                from.to_string()
            } else {
                crate_root(from, files)?
            }
        }
    };
    for segment in segments {
        current = match segment {
            "self" => current,
            "super" => parent_module(&current, files)?,
            name => child(&current, name, files)?,
        };
    }
    Some(current)
}

/// Only outer doc comments (`///`, `/** */`) document an item; plain comments among them are
/// passed over.
fn outer_doc(def: tree_sitter::Node<'_>, src: &[u8]) -> Option<String> {
    common::comments_above(def, src, |text| {
        (text.starts_with("///") && !text.starts_with("////")) || (text.starts_with("/**") && !text.starts_with("/***"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The doc of the function in `src`.
    fn doc(src: &str) -> Option<String> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Rust.grammar()).unwrap();
        let tree = parser.parse(src, None).unwrap();
        let root = tree.root_node();
        let mut cursor = root.walk();
        let def = root.children(&mut cursor).find(|n| n.kind() == "function_item").unwrap();
        Rust.doc(def, src.as_bytes())
    }

    #[test]
    fn line_doc_comments_count() {
        assert_eq!(doc("/// One.\n/// Two.\nfn f() {}").as_deref(), Some("One.\nTwo."));
    }

    #[test]
    fn plain_and_four_slash_comments_do_not() {
        assert_eq!(doc("// Plain.\nfn f() {}"), None);
        assert_eq!(doc("//// Rule.\nfn f() {}"), None);
        assert_eq!(doc("//! Inner.\nfn f() {}"), None);
        assert_eq!(doc("/* Plain. */\nfn f() {}"), None);
        assert_eq!(doc("/*** Rule. */\nfn f() {}"), None);
        assert_eq!(doc("/// Doc.\n// Plain.\nfn f() {}").as_deref(), Some("Doc."));
    }

    #[test]
    fn block_doc_comments_count() {
        assert_eq!(doc("/** Block. */\nfn f() {}").as_deref(), Some("Block."));
    }

    fn imports(src: &str) -> Vec<(String, String, Option<String>)> {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Rust.grammar()).unwrap();
        let tree = parser.parse(src, None).unwrap();
        Rust.imports(tree.root_node(), src.as_bytes()).into_iter().map(|i| (i.local, i.module, i.symbol)).collect()
    }

    fn imp(local: &str, module: &str, symbol: Option<&str>) -> (String, String, Option<String>) {
        (local.into(), module.into(), symbol.map(String::from))
    }

    #[test]
    fn use_trees_become_imports() {
        assert_eq!(imports("use crate::util::helper;"), [imp("helper", "crate::util", Some("helper"))]);
        assert_eq!(imports("use crate::util::helper as h;"), [imp("h", "crate::util", Some("helper"))]);
        assert_eq!(
            imports("use crate::{util::{self, helper}, parser::Parser as P};"),
            [imp("util", "crate::util", None), imp("helper", "crate::util", Some("helper")), imp("P", "crate::parser", Some("Parser"))]
        );
        assert_eq!(imports("use super::*;"), [imp("*", "super", None)]);
        assert_eq!(imports("use serde;\nuse std::io as sio;"), [imp("serde", "serde", None), imp("sio", "std", Some("io"))]);
        assert_eq!(imports("fn f() { use crate::a::b; }"), [imp("b", "crate::a", Some("b"))]);
    }

    #[test]
    fn module_paths_name_files() {
        let files = FileSet::new(["src/lib.rs", "src/util.rs", "src/net/mod.rs", "src/net/tcp.rs", "src/net/tcp/frame.rs", "src/main.rs"]);
        let m = |from: &str, module: &str| Rust.module_files(from, module, &files);
        assert_eq!(m("src/net/tcp.rs", "crate::util"), ["src/util.rs"]);
        assert_eq!(m("src/lib.rs", "util"), ["src/util.rs"]);
        assert_eq!(m("src/lib.rs", "net::tcp::frame"), ["src/net/tcp/frame.rs"]);
        assert_eq!(m("src/net/tcp.rs", "super"), ["src/net/mod.rs"]);
        assert_eq!(m("src/net/tcp.rs", "super::super::util"), ["src/util.rs"]);
        assert_eq!(m("src/net/mod.rs", "self::tcp"), ["src/net/tcp.rs"]);
        assert_eq!(m("src/net/tcp.rs", "frame"), ["src/net/tcp/frame.rs"]);
        assert_eq!(m("src/net/tcp.rs", "util"), ["src/util.rs"]);
        assert!(m("src/lib.rs", "std::io").is_empty());
        assert!(m("src/lib.rs", "crate::nope").is_empty());
    }

    #[test]
    fn attributes_between_doc_and_item_are_skipped() {
        assert_eq!(doc("/// Doc.\n#[inline]\n#[must_use]\nfn f() {}").as_deref(), Some("Doc."));
    }
}
