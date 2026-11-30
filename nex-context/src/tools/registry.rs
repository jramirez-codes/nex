//! Every tool, by name. A new tool is a new file in `tools/` plus one line here.

use crate::tools::{Tool, get_call_chain, get_editing_context, get_file_summary, get_repo_outline, get_symbol_source, refs, search_symbols};

pub struct Registry {
    tools: Vec<Box<dyn Tool>>,
}

impl Registry {
    /// Every tool.
    pub fn all() -> Self {
        Registry {
            tools: vec![
                Box::new(get_repo_outline::GetRepoOutline),
                Box::new(get_file_summary::GetFileSummary),
                Box::new(get_symbol_source::GetSymbolSource),
                Box::new(search_symbols::SearchSymbols),
                Box::new(refs::FIND_USAGES),
                Box::new(refs::GET_CALLERS),
                Box::new(get_call_chain::GetCallChain),
                Box::new(get_editing_context::GetEditingContext),
            ],
        }
    }

    /// Only the given tools (for tests).
    pub fn from_vec(tools: Vec<Box<dyn Tool>>) -> Self {
        Registry { tools }
    }

    /// The tool called `name`.
    pub fn get(&self, name: &str) -> Option<&dyn Tool> {
        self.tools.iter().map(|t| t.as_ref()).find(|t| t.name() == name)
    }

    /// The tools `tools/list` shows, in registry order.
    pub fn listed(&self) -> impl Iterator<Item = &dyn Tool> {
        self.tools.iter().map(|t| t.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn names_are_unique_and_found() {
        let r = Registry::all();
        let mut seen = HashSet::new();
        for t in &r.tools {
            assert!(seen.insert(t.name()), "duplicate {}", t.name());
            assert_eq!(r.get(t.name()).map(|t| t.name()), Some(t.name()));
            assert_eq!(t.schema()["type"], "object", "{}", t.name());
        }
        assert!(r.get("nope").is_none());
    }

    #[test]
    fn lists_every_tool() {
        let names: Vec<_> = Registry::all().listed().map(|t| t.name()).collect();
        let all = [
            "get_repo_outline",
            "get_file_summary",
            "get_symbol_source",
            "search_symbols",
            "find_usages",
            "get_callers",
            "get_call_chain",
            "get_editing_context",
        ];
        assert_eq!(names, all);
    }
}
