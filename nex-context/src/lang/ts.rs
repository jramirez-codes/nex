//! TypeScript, TSX and JavaScript.
//! The three share their hooks:
//!
//! - `signature`: the declaration without its body; a variable's starts at its `const`/`let`/`var`.
//! - `doc`: the JSDoc (`/** */`) above the declaration, or above its `export`.
//! - `imports`: ES-module `import`s and CommonJS `require`s bound to names.
//! - `module_files`: the file a relative module (`./util`) names; packages name none.

use tree_sitter::Node;

use crate::lang::modules::{join, parent};
use crate::lang::{FileSet, Language, common};
use crate::model::Import;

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

    fn signature(&self, def: Node<'_>, src: &[u8]) -> String {
        signature(def, src)
    }

    fn doc(&self, def: Node<'_>, src: &[u8]) -> Option<String> {
        jsdoc(def, src)
    }

    fn imports(&self, root: Node<'_>, src: &[u8]) -> Vec<Import> {
        imports(root, src)
    }

    fn module_files(&self, from: &str, module: &str, files: &FileSet) -> Vec<String> {
        module_file(from, module, files).into_iter().collect()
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
        // The TypeScript grammar has no JSX nodes, so its query can't name them; TSX's can.
        concat!(include_str!("queries/typescript.scm"), "\n", include_str!("queries/tsx.scm"))
    }

    fn scope_separator(&self) -> &'static str {
        "."
    }

    fn signature(&self, def: Node<'_>, src: &[u8]) -> String {
        signature(def, src)
    }

    fn doc(&self, def: Node<'_>, src: &[u8]) -> Option<String> {
        jsdoc(def, src)
    }

    fn imports(&self, root: Node<'_>, src: &[u8]) -> Vec<Import> {
        imports(root, src)
    }

    fn module_files(&self, from: &str, module: &str, files: &FileSet) -> Vec<String> {
        module_file(from, module, files).into_iter().collect()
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

    fn signature(&self, def: Node<'_>, src: &[u8]) -> String {
        signature(def, src)
    }

    fn doc(&self, def: Node<'_>, src: &[u8]) -> Option<String> {
        jsdoc(def, src)
    }

    fn imports(&self, root: Node<'_>, src: &[u8]) -> Vec<Import> {
        imports(root, src)
    }

    fn module_files(&self, from: &str, module: &str, files: &FileSet) -> Vec<String> {
        module_file(from, module, files).into_iter().collect()
    }
}

/// The longest signature kept, as in `common::signature`.
const MAX_SIGNATURE_CHARS: usize = 200;

/// The extensions an extensionless module may have, in the order tried.
const EXTENSIONS: [&str; 9] = ["ts", "tsx", "mts", "cts", "d.ts", "js", "jsx", "mjs", "cjs"];

fn signature(def: Node<'_>, src: &[u8]) -> String {
    if def.kind() != "variable_declarator" {
        return common::signature(def, src);
    }
    let start = def.parent().map_or(def.start_byte(), |declaration| declaration.start_byte());
    let body = def
        .child_by_field_name("value")
        .filter(|value| matches!(value.kind(), "arrow_function" | "function_expression"))
        .and_then(|value| value.child_by_field_name("body"));
    let end = body.map_or(def.end_byte(), |body| body.start_byte());
    let text = String::from_utf8_lossy(src.get(start..end).unwrap_or_default());
    let mut sig = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if body.is_some() {
        if let Some(stripped) = sig.strip_suffix("=>") {
            sig = stripped.trim_end().to_string();
        }
    }
    if let Some((cut, _)) = sig.char_indices().nth(MAX_SIGNATURE_CHARS) {
        sig.truncate(cut);
        sig.push('…');
    }
    sig
}

fn jsdoc(def: Node<'_>, src: &[u8]) -> Option<String> {
    let mut node = def;
    if node.kind() == "variable_declarator" {
        node = node.parent()?;
    }
    if let Some(export) = node.parent().filter(|p| p.kind() == "export_statement") {
        node = export;
    }
    common::comments_above(node, src, |text| text.starts_with("/**") && !text.starts_with("/***"))
}

fn text(node: Node<'_>, src: &[u8]) -> String {
    String::from_utf8_lossy(&src[node.byte_range()]).into_owned()
}

/// A string literal's text without its quotes.
fn unquoted(node: Node<'_>, src: &[u8]) -> String {
    text(node, src).trim_matches(['"', '\'']).to_string()
}

fn named_children(node: Node<'_>) -> Vec<Node<'_>> {
    let mut cursor = node.walk();
    node.named_children(&mut cursor).collect()
}

fn line(node: Node<'_>) -> u32 {
    node.start_position().row as u32 + 1
}

fn imports(root: Node<'_>, src: &[u8]) -> Vec<Import> {
    let mut imports = Vec::new();
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node.kind() {
            "import_statement" => {
                import_statement(node, src, &mut imports);
                continue;
            }
            "variable_declarator" => require_declarator(node, src, &mut imports),
            _ => {}
        }
        // Reversed, so that names on one line come out in source order.
        stack.extend(named_children(node).into_iter().rev());
    }
    imports.sort_by_key(|i| i.line);
    imports
}

/// The imports of one `import` statement; none for a side-effect import.
fn import_statement(node: Node<'_>, src: &[u8], out: &mut Vec<Import>) {
    let line = line(node);
    let mut import = |local: Node<'_>, module: Node<'_>, symbol: Option<String>| {
        out.push(Import { local: text(local, src), module: unquoted(module, src), symbol, line });
    };
    for child in named_children(node) {
        match child.kind() {
            // TypeScript's `import x = require("m")`.
            "import_require_clause" => {
                let local = named_children(child).into_iter().find(|n| n.kind() == "identifier");
                if let (Some(local), Some(module)) = (local, child.child_by_field_name("source")) {
                    import(local, module, None);
                }
            }
            "import_clause" => {
                let Some(module) = node.child_by_field_name("source") else {
                    continue;
                };
                for binding in named_children(child) {
                    match binding.kind() {
                        "identifier" => import(binding, module, Some("default".to_string())),
                        "namespace_import" => {
                            if let Some(local) = named_children(binding).into_iter().find(|n| n.kind() == "identifier") {
                                import(local, module, None);
                            }
                        }
                        "named_imports" => {
                            for specifier in named_children(binding).into_iter().filter(|n| n.kind() == "import_specifier") {
                                if let Some(name) = specifier.child_by_field_name("name") {
                                    let local = specifier.child_by_field_name("alias").unwrap_or(name);
                                    import(local, module, Some(unquoted(name, src)));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// The module `require("m")` loads, if `node` is such a call.
fn required_module(node: Node<'_>, src: &[u8]) -> Option<String> {
    if node.kind() != "call_expression" {
        return None;
    }
    let function = node.child_by_field_name("function")?;
    if function.kind() != "identifier" || text(function, src) != "require" {
        return None;
    }
    match named_children(node.child_by_field_name("arguments")?).as_slice() {
        [module] if module.kind() == "string" => Some(unquoted(*module, src)),
        _ => None,
    }
}

/// The imports of `x = require("m")` or `{ a, b: c } = require("m")`.
fn require_declarator(node: Node<'_>, src: &[u8], out: &mut Vec<Import>) {
    let Some(module) = node.child_by_field_name("value").and_then(|value| required_module(value, src)) else {
        return;
    };
    let Some(name) = node.child_by_field_name("name") else {
        return;
    };
    let line = line(node);
    let mut import = |local: String, symbol: Option<String>| out.push(Import { local, module: module.clone(), symbol, line });
    match name.kind() {
        "identifier" => import(text(name, src), None),
        "object_pattern" => {
            for property in named_children(name) {
                match property.kind() {
                    "shorthand_property_identifier_pattern" => import(text(property, src), Some(text(property, src))),
                    "pair_pattern" => {
                        let key = property.child_by_field_name("key");
                        let value = property.child_by_field_name("value").filter(|v| v.kind() == "identifier");
                        if let (Some(key), Some(value)) = (key, value) {
                            import(text(value, src), Some(unquoted(key, src)));
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

/// The file a relative module names from `from`. TypeScript lets an import write the compiled
/// file's name (`./d.js` for `d.ts`).
fn module_file(from: &str, module: &str, files: &FileSet) -> Option<String> {
    if !module.starts_with("./") && !module.starts_with("../") {
        return None;
    }
    let base = join(parent(from), module)?;
    let mut candidates = vec![base.clone()];
    for (js, ts) in [(".js", ".ts"), (".jsx", ".tsx"), (".mjs", ".mts"), (".cjs", ".cts")] {
        if let Some(stripped) = base.strip_suffix(js) {
            candidates.push(format!("{stripped}{ts}"));
        }
    }
    let index = if base.is_empty() { "index".to_string() } else { format!("{base}/index") };
    for ext in EXTENSIONS {
        candidates.push(format!("{base}.{ext}"));
        candidates.push(format!("{index}.{ext}"));
    }
    files.first_of(&candidates)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(lang: &dyn Language, src: &str) -> tree_sitter::Tree {
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&lang.grammar()).unwrap();
        parser.parse(src, None).unwrap()
    }

    fn imports_of(src: &str) -> Vec<(String, String, Option<String>)> {
        let tree = parse(&TypeScript, src);
        TypeScript.imports(tree.root_node(), src.as_bytes()).into_iter().map(|i| (i.local, i.module, i.symbol)).collect()
    }

    fn imp(local: &str, module: &str, symbol: Option<&str>) -> (String, String, Option<String>) {
        (local.into(), module.into(), symbol.map(String::from))
    }

    #[test]
    fn import_statements_become_imports() {
        assert_eq!(imports_of("import d from \"./a\";"), [imp("d", "./a", Some("default"))]);
        assert_eq!(imports_of("import { a, b as c } from './a';"), [imp("a", "./a", Some("a")), imp("c", "./a", Some("b"))]);
        assert_eq!(imports_of("import * as u from \"./util\";"), [imp("u", "./util", None)]);
        assert_eq!(imports_of("import d, { a } from \"m\";"), [imp("d", "m", Some("default")), imp("a", "m", Some("a"))]);
        assert_eq!(imports_of("import x = require(\"./x\");"), [imp("x", "./x", None)]);
        assert!(imports_of("import \"./side\";").is_empty());
        assert!(imports_of("export { a } from \"./a\";\nconst m = import(\"./b\");").is_empty());
    }

    #[test]
    fn requires_become_imports() {
        assert_eq!(imports_of("const x = require(\"m\");"), [imp("x", "m", None)]);
        assert_eq!(imports_of("const { a, b: c } = require(\"m\");"), [imp("a", "m", Some("a")), imp("c", "m", Some("b"))]);
        assert_eq!(imports_of("function f() { var y = require('./y'); }"), [imp("y", "./y", None)]);
    }

    #[test]
    fn relative_modules_name_files() {
        let files = FileSet::new(["src/a.ts", "src/b/index.ts", "src/c.js", "src/d.ts"]);
        let m = |module: &str| TypeScript.module_files("src/x.ts", module, &files);
        assert_eq!(m("./a"), ["src/a.ts"]);
        assert_eq!(m("./b"), ["src/b/index.ts"]);
        assert_eq!(m("./c"), ["src/c.js"]);
        assert_eq!(m("./d.js"), ["src/d.ts"]);
        assert_eq!(m("../src/a"), ["src/a.ts"]);
        assert!(m("react").is_empty());
        assert!(m("./nope").is_empty());
        assert!(m("../../x").is_empty());
    }

    /// The doc of the first node of kind `kind` in `src`.
    fn doc(src: &str, kind: &str) -> Option<String> {
        let tree = parse(&TypeScript, src);
        let mut stack = vec![tree.root_node()];
        while let Some(node) = stack.pop() {
            if node.kind() == kind {
                return TypeScript.doc(node, src.as_bytes());
            }
            stack.extend(named_children(node).into_iter().rev());
        }
        panic!("no {kind} in {src}");
    }

    #[test]
    fn only_jsdoc_documents() {
        assert_eq!(doc("/** Doc. */\nexport function f() {}", "function_declaration").as_deref(), Some("Doc."));
        assert_eq!(doc("/** Doc. */\nexport const f = () => 1;", "variable_declarator").as_deref(), Some("Doc."));
        assert_eq!(doc("// Plain.\nfunction f() {}", "function_declaration"), None);
        assert_eq!(doc("/*** Rule. */\nfunction f() {}", "function_declaration"), None);
    }

    #[test]
    fn jsdoc_above_a_decorated_class_is_found() {
        assert_eq!(doc("/** Doc. */\n@sealed\nclass A {}", "class_declaration").as_deref(), Some("Doc."));
        assert_eq!(doc("/** Doc. */\n@sealed\nexport class A {}", "class_declaration").as_deref(), Some("Doc."));
    }
}
